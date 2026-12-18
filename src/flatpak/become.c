/* become PROG ARGS: run PROG as the wisp user (1000), with no other groups. The add-on's busybox can't do this itself. */
#include <grp.h>
#include <stdio.h>
#include <unistd.h>
int main(int n, char **v) { if (n < 2) return 2; gid_t g[] = { 29, 44 }; /* audio, video */ if (setgroups(2, g) || setgid(1000) || setuid(1000) || setuid(0) == 0) { perror("become"); return 1; } execv(v[1], v + 1); perror(v[1]); return 127; }
