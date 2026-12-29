/* What the sandbox of a language server lets a program do (38.21b2): it tries one thing itself,
 * named by its arguments, and prints `ok`, or `refused` when the system does not permit it, or
 * another failure. Any of:
 *
 *   read PATH    opens and reads a file        list PATH   lists a folder
 *   stat PATH    asks about a file             write PATH  makes or opens a file to write
 *   exec PATH    becomes another program       fork        makes a process
 *   spawn PATH   starts another program        kill PID    may it signal that process?
 *   sysctl NAME  asks the kernel for a value   load PATH   loads a library
 *   self         signals itself
 *   swap PATH TO puts a link to TO in the place of the empty folder PATH
 *   tcp PORT     connects to 127.0.0.1         unix PATH   connects to a socket
 *   mach NAME    reaches a system service (macOS)
 *   args PID     prints another process's arguments and environment (macOS)
 *   env          prints its own environment
 */
#include <arpa/inet.h>
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/sysctl.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#include <mach/mach.h>
#include <servers/bootstrap.h>

extern char **environ;

static int said(int failed) {
  if (!failed) puts("ok");
  else if (errno == EPERM || errno == EACCES) puts("refused");
  else printf("failed: %s\n", strerror(errno));
  return 0;
}

int main(int argc, char **argv) {
  const char *what = argc > 1 ? argv[1] : "", *with = argc > 2 ? argv[2] : "";
  char byte;
  /* Started by another probe's `spawn` or `exec`, as a shell would be. */
  if (strcmp(what, "-c") == 0) {
    if (strcmp(with, "echo ok") == 0) puts("ok");
    return 0;
  }
  if (strcmp(what, "read") == 0) {
    int file = open(with, O_RDONLY);
    return said(file < 0 || read(file, &byte, 1) < 0);
  }
  if (strcmp(what, "stat") == 0) {
    struct stat about;
    return said(stat(with, &about) != 0);
  }
  if (strcmp(what, "list") == 0) {
    DIR *folder = opendir(with);
    return said(!folder || !readdir(folder));
  }
  if (strcmp(what, "write") == 0) return said(open(with, O_WRONLY | O_CREAT, 0600) < 0);
  if (strcmp(what, "swap") == 0) return said(rmdir(with) != 0 || symlink(argv[3], with) != 0);
  if (strcmp(what, "exec") == 0) {
    char *args[] = {(char *)with, "-c", "echo ok", NULL};
    execv(with, args);
    return said(1);
  }
  if (strcmp(what, "spawn") == 0) {
    char *args[] = {(char *)with, "-c", "exit 0", NULL};
    pid_t child;
    errno = posix_spawn(&child, with, NULL, NULL, args, environ);
    int failed = errno != 0;
    if (!failed) waitpid(child, NULL, 0);
    return said(failed);
  }
  if (strcmp(what, "fork") == 0) {
    pid_t child = fork();
    if (child == 0) _exit(0);
    int failed = child < 0;
    if (!failed) waitpid(child, NULL, 0);
    return said(failed);
  }
  if (strcmp(what, "sysctl") == 0) {
    static char out[4096];
    size_t size = sizeof out;
    return said(sysctlbyname(with, out, &size, NULL, 0) != 0);
  }
  if (strcmp(what, "load") == 0) {
    if (dlopen(with, RTLD_NOW)) return said(0);
    const char *why = dlerror();
    puts(strstr(why, "sandbox blocked") ? "refused" : why);
    return 0;
  }
  if (strcmp(what, "self") == 0) return said(kill(getpid(), SIGWINCH) != 0);
  if (strcmp(what, "kill") == 0) return said(kill((pid_t)atoi(with), 0) != 0);
  if (strcmp(what, "tcp") == 0) {
    struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons((unsigned short)atoi(with))};
    to.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int s = socket(AF_INET, SOCK_STREAM, 0);
    return said(s < 0 || connect(s, (struct sockaddr *)&to, sizeof to) != 0);
  }
  if (strcmp(what, "unix") == 0) {
    struct sockaddr_un to = {.sun_family = AF_UNIX};
    snprintf(to.sun_path, sizeof to.sun_path, "%s", with);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    return said(s < 0 || connect(s, (struct sockaddr *)&to, sizeof to) != 0);
  }
  if (strcmp(what, "mach") == 0) {
    mach_port_t port;
    kern_return_t got = bootstrap_look_up(bootstrap_port, with, &port);
    if (got == KERN_SUCCESS) puts("ok");
    else if (got == BOOTSTRAP_NOT_PRIVILEGED) puts("refused");
    else printf("failed: %d\n", got);
    return 0;
  }
  if (strcmp(what, "args") == 0) {
    static char out[1 << 20];
    size_t size = sizeof out;
    int name[] = {CTL_KERN, KERN_PROCARGS2, atoi(with)};
    if (sysctl(name, 3, out, &size, NULL, 0) != 0) return said(1);
    for (size_t i = sizeof(int); i < size; i++) putchar(out[i] ? out[i] : '\n');
    return 0;
  }
  if (strcmp(what, "env") == 0) {
    for (char **var = environ; *var; var++) puts(*var);
    return 0;
  }
  puts("unknown");
  return 2;
}
