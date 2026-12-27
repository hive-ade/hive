/* What a dev server left behind by a terminal is (37.7): a process of its own session, which
 * outlives the shell that started it. It prints the process's pid and leaves it asleep for 60 s
 * (never longer, whatever the test does); with an argument, one that ignores SIGTERM. The tests
 * build it with `cc`: macOS hides the environment of the system's own programs (`sleep`). */
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <unistd.h>

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        signal(SIGTERM, SIG_IGN);
    }
    pid_t child = fork();
    if (child == 0) {
        setsid();
        int null = open("/dev/null", O_RDWR);
        dup2(null, 0);
        dup2(null, 1);
        dup2(null, 2);
        for (unsigned left = 60; left > 0;) {
            left = sleep(left);
        }
        return 0;
    }
    printf("pid=%d\n", child);
    return child < 0;
}
