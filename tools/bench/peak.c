#include <stdio.h>
#include <unistd.h>
#include <sys/wait.h>
#include <sys/resource.h>
/* peak FILE PROG ARGS...: run PROG, write "maxrss_kb cpu_s" of it to FILE */
int main(int argc, char **argv) {
    pid_t p = fork();
    if (p == 0) { execvp(argv[2], argv + 2); _exit(127); }
    int st; struct rusage ru; wait4(p, &st, 0, &ru);
    FILE *f = fopen(argv[1], "w");
    fprintf(f, "%ld %f\n", ru.ru_maxrss, ru.ru_utime.tv_sec + ru.ru_utime.tv_usec / 1e6 + ru.ru_stime.tv_sec + ru.ru_stime.tv_usec / 1e6);
    fclose(f);
    return WIFEXITED(st) ? WEXITSTATUS(st) : 1;
}
