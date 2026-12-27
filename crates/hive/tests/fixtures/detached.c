/* What a dev server left behind by a terminal is (37.7): a process of its own session, which
 * outlives the shell that started it. It prints the process's pid and leaves it asleep for 60 s
 * (never longer, whatever the test does); with `x`, one that ignores SIGTERM; with `t`, one that
 * holds a terminal with a process at work in it, as any multiplexer's server does. The tests build
 * it with `cc`: macOS hides the environment of the system's own programs (`sleep`). */
#define _XOPEN_SOURCE 600
#define _DARWIN_C_SOURCE
#define _DEFAULT_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/ioctl.h>
#include <unistd.h>

/* Starts a process whose controlling terminal is a new one, held by this one. */
static void work_in_a_terminal(void) {
    int master = posix_openpt(O_RDWR | O_NOCTTY);
    grantpt(master);
    unlockpt(master);
    if (fork() == 0) {
        setsid();
        ioctl(open(ptsname(master), O_RDWR), TIOCSCTTY, 0);
        close(master);
        sleep(60);
        _exit(0);
    }
}

int main(int argc, char **argv) {
    char how = argc > 1 ? argv[1][0] : 0;
    if (how == 'x') {
        signal(SIGTERM, SIG_IGN);
    }
    pid_t child = fork();
    if (child == 0) {
        setsid();
        int null = open("/dev/null", O_RDWR);
        dup2(null, 0);
        dup2(null, 1);
        dup2(null, 2);
        if (how == 't') {
            work_in_a_terminal();
        }
        for (unsigned left = 60; left > 0;) {
            left = sleep(left);
        }
        return 0;
    }
    printf("pid=%d\n", child);
    return child < 0;
}
