/* A stand-in for a language server (30.2a): never a real one in the tests. It speaks LSP's
 * framing on stdin and stdout and does what its arguments say, any of:
 *
 *   full          answers `initialize` with whole-text sync (1) instead of incremental (2)
 *   progress      on `initialized`, asks for a progress token and reports "Indexing 1/2"
 *   progress-end  as `progress`, then ends it at once
 *   asks          on `initialized`, asks the client three things (configuration, a
 *                 registration and an unknown method); their answers are logged
 *   crash         exits with 3 once `initialized` comes
 *   crash-start   exits with 3 before reading anything
 *   flood         after answering `initialize`, announces a 17 MB message and stops
 *   garbage       after answering `initialize`, writes a header with no length
 *   noisy         writes 100 KB to stderr at start
 *   child         starts a child in its group that sleeps 60 s
 *   hang          ignores `shutdown`, `exit`, SIGTERM and its stdin closing
 *   deaf          as `hang`, but SIGTERM ends it
 *   memory        takes 64 MB at start
 *   slow-init     waits 2 s before answering `initialize`
 *   noread        never reads its input (a signal ends it)
 *   push=N        after each `didOpen` and `didChange`, pushes N diagnostics for that file at its
 *                 version (first one for a file never opened), and none on `didClose`
 *   stale         as `push=2`, at the version before the file's
 *   pull=N        serves diagnostics (`diagnosticProvider`): `textDocument/diagnostic` answers N
 *   pull-wait     with `pull=N`, answers each `textDocument/diagnostic` 500 ms late
 *   raw-uri       pushes each file's URI with its `%XX` decoded (as rust-analyzer leaves
 *                 `()` and others unescaped)
 *   indexing      with `pull=N`, reports progress from `initialized`, fails the first
 *                 `textDocument/diagnostic` ("still indexing"), then ends the progress
 *   pull-false    says `"diagnosticProvider": false` (no pulls)
 *   push-uri=U    after each `didOpen` and `didChange` of another file, pushes one diagnostic
 *                 for the URI U (any number of them)
 *   highlight     offers `documentHighlightProvider` and answers `textDocument/documentHighlight`
 *                 with three ranges: three characters from the position asked about, the first
 *                 character of the text, and one on line 99
 *   highlight-slow  as `highlight`, but answers it only by being cancelled
 *   highlight-many  as `highlight`, but answers it with 1500 copies of the first character
 *   highlight-late  as `highlight`, but answers it 0.5 s late
 *   hover         says it can hover; answers `textDocument/hover` by the position's line:
 *                 0 a string, 1 a list of MarkedStrings with a range, 2 plain text, 3 Markdown
 *                 of 36,000 bytes of "€", 4 a range past the text, any other `null`
 *   symbols       says it lists symbols (`documentSymbolProvider`)
 *   symbols-flat  answers `textDocument/documentSymbol` with a flat list, not a tree
 *   symbols-many  answers it with 5002 symbols
 *   symbols-slow  answers it after 500 ms
 *
 * Every message it reads is appended, one per line, to the file a `log=<path>` argument names. Other
 * requests are answered `{"method": <their method>}`; `test/error` with an error, `test/big`
 * with a list of 3000 numbers, `test/slow` not until it is cancelled. Its stdin closing ends it.
 */
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <unistd.h>

static const char *log_path;

static int has(int argc, char **argv, const char *mode) {
  for (int i = 1; i < argc; i++)
    if (strcmp(argv[i], mode) == 0) return 1;
  return 0;
}

static void send_body(const char *body) {
  printf("Content-Length: %zu\r\n\r\n%s", strlen(body), body);
  fflush(stdout);
}

/* The string value after `"key":"` in `body`, into `out` (at most `size` - 1 bytes). */
static int string_field(const char *body, const char *key, char *out, size_t size) {
  char pattern[64];
  snprintf(pattern, sizeof pattern, "\"%s\":\"", key);
  const char *at = strstr(body, pattern);
  if (!at) return 0;
  at += strlen(pattern);
  size_t n = 0;
  while (at[n] && at[n] != '"' && n + 1 < size) n++;
  memcpy(out, at, n);
  out[n] = 0;
  return 1;
}

/* The number after `"key":` in `body`, or -1. */
static long number_field(const char *body, const char *key) {
  char pattern[64];
  snprintf(pattern, sizeof pattern, "\"%s\":", key);
  const char *at = strstr(body, pattern);
  if (!at) return -1;
  return strtol(at + strlen(pattern), NULL, 10);
}

/* The integer value of the argument `name=N`, or -1. */
static long arg_number(int argc, char **argv, const char *name) {
  size_t n = strlen(name);
  for (int i = 1; i < argc; i++)
    if (strncmp(argv[i], name, n) == 0 && argv[i][n] == '=') return strtol(argv[i] + n + 1, NULL, 10);
  return -1;
}

/* `count` diagnostics as a JSON list, each from line 0 character 1 to line 1 character 2, its
 * severity going round 1 to 4; freed by the caller. */
static char *diagnostic_list(long count) {
  size_t size = 160 * (size_t)(count > 0 ? count : 0) + 8;
  char *list = malloc(size);
  if (!list) exit(4);
  int n = snprintf(list, size, "[");
  for (long i = 0; i < count; i++)
    n += snprintf(list + n, size - n,
                  "%s{\"range\":{\"start\":{\"line\":0,\"character\":1},\"end\":{\"line\":1,\"character\":2}},"
                  "\"severity\":%ld,\"code\":%ld,\"message\":\"problem %ld\"}",
                  i ? "," : "", i % 4 + 1, i, i);
  snprintf(list + n, size - n, "]");
  return list;
}

/* `uri` with each `%XX` decoded, in place. */
static void decode(char *uri) {
  char *out = uri;
  for (char *at = uri; *at; at++) {
    unsigned int byte;
    if (at[0] == '%' && at[1] && at[2] && sscanf(at + 1, "%2x", &byte) == 1) {
      *out++ = (char)byte;
      at += 2;
    } else {
      *out++ = *at;
    }
  }
  *out = 0;
}

/* Pushes `count` diagnostics for `uri` at `version` (none: -1). */
static void push(const char *uri, long version, long count) {
  char *list = diagnostic_list(count);
  size_t size = strlen(list) + strlen(uri) + 160;
  char *body = malloc(size);
  if (!body) exit(4);
  if (version < 0)
    snprintf(body, size, "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"%s\",\"diagnostics\":%s}}", uri, list);
  else
    snprintf(body, size, "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"%s\",\"version\":%ld,\"diagnostics\":%s}}", uri, version, list);
  send_body(body);
  free(body);
  free(list);
}

static void log_line(const char *body) {
  const char *file = log_path;
  if (!file) return;
  FILE *log = fopen(file, "a");
  if (!log) return;
  fprintf(log, "%s\n", body);
  fclose(log);
}

/* `documentSymbol`'s answer (30.4c): a tree (class `Outer` on line 0 holding method `inner`
 * on line 1, then function `free` on line 3), or with `flat` the same three as a flat list of
 * `SymbolInformation`s, or with `many` a class holding 5001 variables `v0`… on lines 1…. */
static void send_symbols(long id, int flat, int many) {
  static const char *range =
      "\"range\":{\"start\":{\"line\":%d,\"character\":0},\"end\":{\"line\":%d,\"character\":1}},"
      "\"selectionRange\":{\"start\":{\"line\":%d,\"character\":%d},\"end\":{\"line\":%d,\"character\":9}}";
  size_t size = 5002 * 256 + 256;
  char *out = malloc(size);
  if (!out) exit(4);
  int n = snprintf(out, size, "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":[", id);
  if (flat) {
    const char *names[] = {"Outer", "inner", "free"};
    int kinds[] = {5, 6, 12}, lines[] = {0, 1, 3};
    for (int i = 0; i < 3; i++)
      n += snprintf(out + n, size - n,
                    "%s{\"name\":\"%s\",\"kind\":%d,\"location\":{\"uri\":\"file:///w/a.fk\","
                    "\"range\":{\"start\":{\"line\":%d,\"character\":2},\"end\":{\"line\":%d,\"character\":3}}}}",
                    i ? "," : "", names[i], kinds[i], lines[i], lines[i]);
  } else {
    int count = many ? 5001 : 1;
    n += snprintf(out + n, size - n, "{\"name\":\"Outer\",\"kind\":5,");
    n += snprintf(out + n, size - n, range, 0, 9, 0, 6, 0);
    n += snprintf(out + n, size - n, ",\"children\":[");
    for (int i = 0; i < count; i++) {
      if (many)
        n += snprintf(out + n, size - n, "%s{\"name\":\"v%d\",\"kind\":13,", i ? "," : "", i);
      else
        n += snprintf(out + n, size - n, "{\"name\":\"inner\",\"kind\":6,");
      n += snprintf(out + n, size - n, range, i + 1, i + 1, i + 1, 4, i + 1);
      n += snprintf(out + n, size - n, "}");
    }
    n += snprintf(out + n, size - n, "]}");
    if (!many) {
      n += snprintf(out + n, size - n, ",{\"name\":\"free\",\"kind\":12,");
      n += snprintf(out + n, size - n, range, 3, 4, 3, 9, 3);
      n += snprintf(out + n, size - n, "}");
    }
  }
  snprintf(out + n, size - n, "]}");
  send_body(out);
  free(out);
}

/* One message's body, or NULL at the end of stdin. */
static char *read_message(void) {
  char line[256];
  long length = -1;
  while (fgets(line, sizeof line, stdin)) {
    if (strcmp(line, "\r\n") == 0) break;
    if (strncasecmp(line, "Content-Length:", 15) == 0) length = strtol(line + 15, NULL, 10);
  }
  if (length < 0 || length > 64L * 1024 * 1024) return NULL;
  char *body = malloc((size_t)length + 1);
  if (!body) return NULL;
  if (fread(body, 1, (size_t)length, stdin) != (size_t)length) {
    free(body);
    return NULL;
  }
  body[length] = 0;
  return body;
}

/* The answer to `textDocument/hover` `id` at `line`. */
static void hover(long id, long line) {
  static const char *results[] = {
      "{\"contents\":\"**x**: number\"}",
      "{\"contents\":[\"A *value*\",{\"language\":\"rust\",\"value\":\"let x: u8\"}],"
      "\"range\":{\"start\":{\"line\":1,\"character\":1},\"end\":{\"line\":1,\"character\":3}}}",
      "{\"contents\":{\"kind\":\"plaintext\",\"value\":\"a < b\"}}",
      NULL,
      "{\"contents\":\"far\",\"range\":{\"start\":{\"line\":9,\"character\":0},"
      "\"end\":{\"line\":9,\"character\":1}}}",
  };
  char head[128];
  snprintf(head, sizeof head, "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":", id);
  if (line == 3) {
    size_t size = 36000 + 256;
    char *big = malloc(size);
    if (!big) return;
    int n = snprintf(big, size, "%s{\"contents\":{\"kind\":\"markdown\",\"value\":\"", head);
    for (int i = 0; i < 12000; i++) n += snprintf(big + n, size - n, "\xe2\x82\xac");
    snprintf(big + n, size - n, "\"}}}");
    send_body(big);
    free(big);
    return;
  }
  const char *result = line >= 0 && line <= 4 ? results[line] : "null";
  char reply[512];
  snprintf(reply, sizeof reply, "%s%s}", head, result);
  send_body(reply);
}

int main(int argc, char **argv) {
  for (int i = 1; i < argc; i++)
    if (strncmp(argv[i], "log=", 4) == 0) log_path = argv[i] + 4;
  char reply[1024];
  long slow = -1;
  long pushed = has(argc, argv, "stale") ? 2 : arg_number(argc, argv, "push");
  long pulled = arg_number(argc, argv, "pull");
  int others = 0;
  for (int i = 1; i < argc; i++)
    if (strncmp(argv[i], "push-uri=", 9) == 0) others = 1;
  int indexed = !has(argc, argv, "indexing");
  if (has(argc, argv, "crash-start")) return 3;
  while (has(argc, argv, "noread")) pause();
  if (has(argc, argv, "hang")) signal(SIGTERM, SIG_IGN);
  if (has(argc, argv, "noisy")) {
    for (int i = 0; i < 1000; i++)
      fprintf(stderr, "noise %04d: ..........................................................................................\n", i);
    fflush(stderr);
  }
  if (has(argc, argv, "child") && fork() == 0) {
    sleep(60);
    return 0;
  }
  if (has(argc, argv, "memory")) {
    size_t size = 64u * 1024 * 1024;
    char *block = malloc(size);
    if (block) memset(block, 1, size);
  }
  char *body;
  while ((body = read_message())) {
    log_line(body);
    char method[128] = "";
    string_field(body, "method", method, sizeof method);
    long id = number_field(body, "id");
    if (strcmp(method, "initialize") == 0) {
      if (has(argc, argv, "slow-init")) sleep(2);
      int highlight = has(argc, argv, "highlight") || has(argc, argv, "highlight-slow") ||
                      has(argc, argv, "highlight-many") || has(argc, argv, "highlight-late");
      snprintf(reply, sizeof reply,
               "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":{\"capabilities\":{\"textDocumentSync\":%d%s%s%s%s}}}",
               id, has(argc, argv, "full") ? 1 : 2,
               pulled >= 0 ? ",\"diagnosticProvider\":{\"interFileDependencies\":false,\"workspaceDiagnostics\":false}"
               : has(argc, argv, "pull-false") ? ",\"diagnosticProvider\":false" : "",
               highlight ? ",\"documentHighlightProvider\":true" : "",
               has(argc, argv, "hover") ? ",\"hoverProvider\":true" : "",
               has(argc, argv, "symbols") ? ",\"documentSymbolProvider\":true" : "");
      send_body(reply);
      if (has(argc, argv, "flood")) {
        printf("Content-Length: 17000000\r\n\r\n{");
        fflush(stdout);
        sleep(60);
      }
      if (has(argc, argv, "garbage")) {
        printf("Content-Type: x\r\n\r\n");
        fflush(stdout);
      }
    } else if (strcmp(method, "initialized") == 0) {
      if (has(argc, argv, "crash")) return 3;
      if (has(argc, argv, "progress") || has(argc, argv, "progress-end") || !indexed) {
        send_body("{\"jsonrpc\":\"2.0\",\"id\":1000,\"method\":\"window/workDoneProgress/create\",\"params\":{\"token\":\"t\"}}");
        send_body("{\"jsonrpc\":\"2.0\",\"method\":\"$/progress\",\"params\":{\"token\":\"t\",\"value\":{\"kind\":\"begin\",\"title\":\"Indexing\"}}}");
        send_body("{\"jsonrpc\":\"2.0\",\"method\":\"$/progress\",\"params\":{\"token\":\"t\",\"value\":{\"kind\":\"report\",\"message\":\"1/2\",\"percentage\":50}}}");
      }
      if (has(argc, argv, "progress-end"))
        send_body("{\"jsonrpc\":\"2.0\",\"method\":\"$/progress\",\"params\":{\"token\":\"t\",\"value\":{\"kind\":\"end\"}}}");
      if (has(argc, argv, "asks")) {
        send_body("{\"jsonrpc\":\"2.0\",\"id\":2001,\"method\":\"workspace/configuration\",\"params\":{\"items\":[{},{}]}}");
        send_body("{\"jsonrpc\":\"2.0\",\"id\":2002,\"method\":\"client/registerCapability\",\"params\":{}}");
        send_body("{\"jsonrpc\":\"2.0\",\"id\":2003,\"method\":\"unknown/method\",\"params\":{}}");
        send_body("{\"jsonrpc\":\"2.0\",\"method\":\"window/logMessage\",\"params\":{\"type\":3,\"message\":\"hi\"}}");
      }
    } else if ((pushed >= 0 || others) && strncmp(method, "textDocument/did", 16) == 0) {
      char uri[1024] = "";
      string_field(body, "uri", uri, sizeof uri);
      long version = number_field(body, "version");
      if (strcmp(method, "textDocument/didClose") == 0) {
        if (pushed >= 0) push(uri, -1, 0);
      } else {
        for (int i = 1; i < argc; i++)
          if (strncmp(argv[i], "push-uri=", 9) == 0 && strcmp(argv[i] + 9, uri) != 0)
            push(argv[i] + 9, -1, 1);
        if (pushed >= 0) {
          push("file:///elsewhere.fk", -1, 1);
          if (has(argc, argv, "raw-uri")) decode(uri);
          push(uri, has(argc, argv, "stale") ? version - 1 : version, pushed);
        }
      }
    } else if (strcmp(method, "shutdown") == 0) {
      if (!has(argc, argv, "hang") && !has(argc, argv, "deaf")) {
        snprintf(reply, sizeof reply, "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":null}", id);
        send_body(reply);
      }
    } else if (strcmp(method, "exit") == 0) {
      if (!has(argc, argv, "hang") && !has(argc, argv, "deaf")) return 0;
    } else if (strcmp(method, "$/cancelRequest") == 0) {
      long cancelled = number_field(body, "id");
      if (cancelled == slow) {
        snprintf(reply, sizeof reply,
                 "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"error\":{\"code\":-32800,\"message\":\"cancelled\"}}",
                 slow);
        send_body(reply);
        slow = -1;
      }
    } else if (id >= 0 && method[0]) {
      if (strcmp(method, "textDocument/hover") == 0) {
        hover(id, number_field(body, "line"));
      } else if (strcmp(method, "test/slow") == 0 ||
          (strcmp(method, "textDocument/documentHighlight") == 0 && has(argc, argv, "highlight-slow"))) {
        slow = id;
      } else if (strcmp(method, "textDocument/documentHighlight") == 0 && has(argc, argv, "highlight-many")) {
        const char *one = "{\"range\":{\"start\":{\"line\":0,\"character\":0},\"end\":{\"line\":0,\"character\":1}}}";
        size_t size = 1500 * (strlen(one) + 1) + 128;
        char *many = malloc(size);
        if (!many) return 4;
        int n = snprintf(many, size, "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":[", id);
        for (int i = 0; i < 1500; i++) n += snprintf(many + n, size - n, i ? ",%s" : "%s", one);
        snprintf(many + n, size - n, "]}");
        send_body(many);
        free(many);
      } else if (strcmp(method, "textDocument/documentHighlight") == 0) {
        if (has(argc, argv, "highlight-late")) usleep(500000);
        long line = number_field(body, "line"), character = number_field(body, "character");
        snprintf(reply, sizeof reply,
                 "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":["
                 "{\"range\":{\"start\":{\"line\":%ld,\"character\":%ld},\"end\":{\"line\":%ld,\"character\":%ld}},\"kind\":2},"
                 "{\"range\":{\"start\":{\"line\":0,\"character\":0},\"end\":{\"line\":0,\"character\":1}}},"
                 "{\"range\":{\"start\":{\"line\":99,\"character\":0},\"end\":{\"line\":99,\"character\":1}}}]}",
                 id, line, character, line, character + 3);
        send_body(reply);
      } else if (strcmp(method, "test/error") == 0) {
        snprintf(reply, sizeof reply,
                 "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"error\":{\"code\":-32000,\"message\":\"it failed\"}}", id);
        send_body(reply);
      } else if (strcmp(method, "textDocument/documentSymbol") == 0) {
        if (has(argc, argv, "symbols-slow")) usleep(500 * 1000);
        send_symbols(id, has(argc, argv, "symbols-flat"), has(argc, argv, "symbols-many"));
      } else if (strcmp(method, "textDocument/diagnostic") == 0 && pulled >= 0) {
        if (has(argc, argv, "pull-wait")) usleep(500 * 1000);
        if (!indexed) {
          snprintf(reply, sizeof reply,
                   "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"error\":{\"code\":-32001,\"message\":\"still indexing\"}}", id);
          send_body(reply);
          send_body("{\"jsonrpc\":\"2.0\",\"method\":\"$/progress\",\"params\":{\"token\":\"t\",\"value\":{\"kind\":\"end\"}}}");
          indexed = 1;
          free(body);
          continue;
        }
        char *list = diagnostic_list(pulled);
        size_t size = strlen(list) + 128;
        char *answer = malloc(size);
        if (!answer) return 4;
        snprintf(answer, size, "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":{\"kind\":\"full\",\"items\":%s}}", id, list);
        send_body(answer);
        free(answer);
        free(list);
      } else if (strcmp(method, "test/big") == 0) {
        size_t size = 3000 * 6 + 128;
        char *big = malloc(size);
        if (!big) return 4;
        int n = snprintf(big, size, "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":[", id);
        for (int i = 0; i < 3000; i++) n += snprintf(big + n, size - n, i ? ",%d" : "%d", i);
        snprintf(big + n, size - n, "]}");
        send_body(big);
        free(big);
      } else {
        snprintf(reply, sizeof reply, "{\"jsonrpc\":\"2.0\",\"id\":%ld,\"result\":{\"method\":\"%s\"}}", id, method);
        send_body(reply);
      }
    }
    free(body);
  }
  /* Only SIGKILL ends it. */
  while (has(argc, argv, "hang") || has(argc, argv, "deaf")) pause();
  return 0;
}
