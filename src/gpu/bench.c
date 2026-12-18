/* Wisp's stress test: the processor, memory and graphics chip, one at a time and then all together.
   Runs inside the full browser's pack (which has the graphics drivers), started by `full bench`.
   Usage: wispbench quick|full [seconds of the long run]
   Prints lines for Wisp to show:  P <percent> <what>   R <key> <value> <unit>|<name>   L <note>
   and, last of all, "@json" and the whole report on one line.
   Everything that touches the PC (sensors, threads, OpenGL ES through EGL) is kept in plain C so the same
   tests can later be built for Windows and the two compared fairly. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <math.h>
#include <time.h>
#include <pthread.h>
#include <glob.h>
#include <unistd.h>
#include <stdint.h>

typedef void *P; typedef unsigned U; typedef int I; typedef float F;
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static int NT; static int QUICK; static double T0, PLAN, DONE_S;

/* ------------------------------------------------------------ the report, built as it goes */
static char *J; static size_t JN, JC;
static void jsv(const char *f, va_list a) { for (;;) { va_list b; va_copy(b, a); int n = vsnprintf(J + JN, JC - JN, f, b); va_end(b); if (n >= 0 && JN + n < JC) { JN += n; return; } JC = JC * 2 + 4096 + (n > 0 ? n : 0); J = realloc(J, JC); } }
static void js(const char *f, ...) { va_list a; va_start(a, f); jsv(f, a); va_end(a); }
static void jstr(const char *s) { js("\""); for (; *s; s++) { if (*s == '"' || *s == '\\') js("\\%c", *s); else if ((unsigned char)*s < 32) js(" "); else js("%c", *s); } js("\""); }

static void progress(double add, const char *what) { DONE_S += add; int p = (int)(100 * DONE_S / PLAN); if (p > 99) p = 99; printf("P %d %s\n", p, what); }
static double CV[6], GV[3]; static int nres; static void result(const char *key, double v, const char *unit, const char *name) { static const char *ck[9] = { "cpu1_hash", "cpu1_phys", "cpu1_sort", "cpun_hash", "cpun_phys", "cpun_sort", "gpu_lights", "gpu_geom", "gpu_fill" }; for (int i = 0; i < 9; i++) if (!strcmp(key, ck[i])) { if (i < 6) CV[i] = v; else GV[i - 6] = v; } printf("R %s %.4g %s|%s\n", key, v, unit, name); js("%s\"%s\":%.6g", nres++ ? "," : "", key, v); }

/* ------------------------------------------------------------ sensors */
static char *slurp(const char *p, char *b, int n) { FILE *f = fopen(p, "r"); if (!f) return 0; int k = fread(b, 1, n - 1, f); fclose(f); if (k <= 0) return 0; b[k] = 0; return b; }
static double num(const char *p) { char b[64]; return slurp(p, b, 64) ? atof(b) : -1; }
/* the fastest core: averaging in the idle ones would make a one-core test look slow */
static double cpu_mhz(void) { glob_t g; double m = -1; if (glob("/sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_cur_freq", 0, 0, &g) == 0) { for (size_t i = 0; i < g.gl_pathc; i++) { double v = num(g.gl_pathv[i]) / 1000; if (v > m) m = v; } globfree(&g); } return m; }
static char TEMP_PATH[300];
static void find_temp(void) { glob_t g; char b[64], p[300]; if (glob("/sys/class/hwmon/hwmon*", 0, 0, &g) == 0) { for (size_t i = 0; i < g.gl_pathc && !TEMP_PATH[0]; i++) { snprintf(p, 300, "%s/name", g.gl_pathv[i]); if (!slurp(p, b, 64)) continue; if (!strncmp(b, "coretemp", 8) || !strncmp(b, "k10temp", 7) || !strncmp(b, "zenpower", 8) || !strncmp(b, "cpu_thermal", 11)) snprintf(TEMP_PATH, 300, "%s/temp1_input", g.gl_pathv[i]); } globfree(&g); }
  if (!TEMP_PATH[0] && glob("/sys/class/thermal/thermal_zone*", 0, 0, &g) == 0) { for (size_t i = 0; i < g.gl_pathc && !TEMP_PATH[0]; i++) { snprintf(p, 300, "%s/type", g.gl_pathv[i]); if (slurp(p, b, 64) && (!strncmp(b, "x86_pkg_temp", 12) || !strncmp(b, "acpitz", 6))) snprintf(TEMP_PATH, 300, "%s/temp", g.gl_pathv[i]); } globfree(&g); } }
static double temp_c(void) { if (!TEMP_PATH[0]) return -1; double v = num(TEMP_PATH); return v > 0 ? v / 1000 : -1; }
static double gpu_mhz(void) { glob_t g; double v = -1; char b[2048]; if (glob("/sys/class/drm/card[0-9]/gt_act_freq_mhz", 0, 0, &g) == 0) { v = num(g.gl_pathv[0]); globfree(&g); if (v >= 0) return v; }
  if (glob("/sys/class/drm/card[0-9]/device/pp_dpm_sclk", 0, 0, &g) == 0) { if (slurp(g.gl_pathv[0], b, 2048)) { char *s = strchr(b, '*'); if (s) { while (s > b && s[-1] != '\n') s--; char *c = strchr(s, ':'); if (c) v = atof(c + 1); } } globfree(&g); } return v; }
static double rapl_e = -1, rapl_t, rapl_max;
static double pkg_watts(void) { double e = num("/sys/class/powercap/intel-rapl:0/energy_uj"), t = now(); if (e < 0) return -1; if (rapl_max <= 0) rapl_max = num("/sys/class/powercap/intel-rapl:0/max_energy_range_uj"); double w = -1; if (rapl_e >= 0 && t > rapl_t) { double d = e - rapl_e; if (d < 0) d += rapl_max; w = d / 1e6 / (t - rapl_t); } rapl_e = e; rapl_t = t; return w; }
static char BAT[200]; static int on_mains(void) { glob_t g; char b[64], p[300]; int r = -1; if (glob("/sys/class/power_supply/*", 0, 0, &g)) return -1; for (size_t i = 0; i < g.gl_pathc; i++) { snprintf(p, 300, "%s/type", g.gl_pathv[i]); if (!slurp(p, b, 64)) continue; if (!strncmp(b, "Mains", 5)) { snprintf(p, 300, "%s/online", g.gl_pathv[i]); double o = num(p); if (o >= 0) r = r == 1 ? 1 : (int)o; } else if (!strncmp(b, "Battery", 7) && !BAT[0]) snprintf(BAT, 200, "%s", g.gl_pathv[i]); } globfree(&g); return r; }
/* What the battery gives out. While charging, its numbers are the charger filling it, so they mean nothing here. */
static double bat_watts(void) { if (!BAT[0]) return -1; char p[300], b[64]; snprintf(p, 300, "%s/status", BAT); if (!slurp(p, b, 64) || strncmp(b, "Discharging", 11)) return -1; snprintf(p, 300, "%s/power_now", BAT); double w = num(p); if (w > 0) return w / 1e6; snprintf(p, 300, "%s/voltage_now", BAT); double v = num(p); snprintf(p, 300, "%s/current_now", BAT); double c = num(p); return v > 0 && c > 0 ? v * c / 1e12 : -1; }
static int bat_pct(void) { if (!BAT[0]) return -1; char p[300]; snprintf(p, 300, "%s/capacity", BAT); return (int)num(p); }

typedef struct { float t, mhz, temp, gmhz, pw, bw; signed char ac, stage; } Sample;
static Sample SAM[6000]; static volatile int NS, STAGE, QUIT_SAMPLER;
static const char *STAGES[16]; static int NSTAGE;
static int stage(const char *name) { STAGES[NSTAGE] = name; STAGE = NSTAGE; return NSTAGE++; }
static void *sampler(void *_) { (void)_; while (!QUIT_SAMPLER) { Sample s = { (float)(now() - T0), (float)cpu_mhz(), (float)temp_c(), (float)gpu_mhz(), (float)pkg_watts(), (float)bat_watts(), (signed char)on_mains(), (signed char)STAGE }; if (NS < 6000) SAM[NS++] = s; for (int i = 0; i < 10 && !QUIT_SAMPLER; i++) usleep(100000); } return 0; }
/* average, peak and so on of one sensor during one stage */
static void stage_stats(int st, double *mhz, double *tmax, double *pw, double *bw, double *gmhz) { double a[5] = { 0 }; int n[5] = { 0 }; *tmax = -1; for (int i = 0; i < NS; i++) { if (SAM[i].stage != st) continue; float v[5] = { SAM[i].mhz, SAM[i].temp, SAM[i].pw, SAM[i].bw, SAM[i].gmhz }; for (int k = 0; k < 5; k++) if (v[k] > 0) { a[k] += v[k]; n[k]++; } if (SAM[i].temp > *tmax) *tmax = SAM[i].temp; } *mhz = n[0] ? a[0] / n[0] : -1; *pw = n[2] ? a[2] / n[2] : -1; *bw = n[3] ? a[3] / n[3] : -1; *gmhz = n[4] ? a[4] / n[4] : -1; }

/* ------------------------------------------------------------ processor jobs: each runs for `secs` and says how much it did */
static const uint32_t K256[64] = { 0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2 };
#define ROR(x, n) (((x) >> (n)) | ((x) << (32 - (n))))
static void sha_block(uint32_t *h, const uint8_t *p) { uint32_t w[64], a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], k = h[7];
  for (int i = 0; i < 16; i++) w[i] = (uint32_t)p[i * 4] << 24 | p[i * 4 + 1] << 16 | p[i * 4 + 2] << 8 | p[i * 4 + 3];
  for (int i = 16; i < 64; i++) { uint32_t s0 = ROR(w[i - 15], 7) ^ ROR(w[i - 15], 18) ^ (w[i - 15] >> 3), s1 = ROR(w[i - 2], 17) ^ ROR(w[i - 2], 19) ^ (w[i - 2] >> 10); w[i] = w[i - 16] + s0 + w[i - 7] + s1; }
  for (int i = 0; i < 64; i++) { uint32_t t1 = k + (ROR(e, 6) ^ ROR(e, 11) ^ ROR(e, 25)) + ((e & f) ^ (~e & g)) + K256[i] + w[i], t2 = (ROR(a, 2) ^ ROR(a, 13) ^ ROR(a, 22)) + ((a & b) ^ (a & c) ^ (b & c)); k = g; g = f; f = e; e = d + t1; d = c; c = b; b = a; a = t1 + t2; }
  h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e; h[5] += f; h[6] += g; h[7] += k; }
static volatile uint32_t SINK;
/* megabytes hashed */
static double job_hash(double secs) { static __thread uint8_t buf[65536]; for (int i = 0; i < 65536; i++) buf[i] = i * 31 + 7; uint32_t h[8] = { 0x6a09e667 }; double t = now(), n = 0; while (now() - t < secs) { for (int i = 0; i < 65536; i += 64) sha_block(h, buf + i); buf[h[0] & 0xffff] ^= 1; n += 65536 / 1e6; } SINK += h[0]; return n; }
/* millions of pull-between-two-bodies sums, like the physics in a game */
enum { NB = 512 };
static void nbody_step(F *px, F *py, F *pz, F *vx, F *vy, F *vz, int a, int b, int n) { for (int i = a; i < b; i++) { F ax = 0, ay = 0, az = 0, xi = px[i], yi = py[i], zi = pz[i]; for (int j = 0; j < n; j++) { F dx = px[j] - xi, dy = py[j] - yi, dz = pz[j] - zi, d2 = dx * dx + dy * dy + dz * dz + .05f, r = 1.f / sqrtf(d2), r3 = r * r * r; ax += dx * r3; ay += dy * r3; az += dz * r3; } vx[i] += ax * .0005f; vy[i] += ay * .0005f; vz[i] += az * .0005f; } }
static void nbody_move(F *px, F *py, F *pz, F *vx, F *vy, F *vz, int n) { for (int i = 0; i < n; i++) { px[i] += vx[i] * .01f; py[i] += vy[i] * .01f; pz[i] += vz[i] * .01f; F d = px[i] * px[i] + py[i] * py[i] + pz[i] * pz[i]; if (d > 400) { vx[i] *= -.5f; vy[i] *= -.5f; vz[i] *= -.5f; } } }
static void nbody_init(F *p, int n) { uint32_t r = 99; for (int i = 0; i < n * 6; i++) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; p[i] = i < n * 3 ? ((r & 0xffff) / 65535.f - .5f) * 16 : 0; } }
static double job_phys(double secs) { static __thread F s[NB * 6]; nbody_init(s, NB); double t = now(), n = 0; while (now() - t < secs) { nbody_step(s, s + NB, s + 2 * NB, s + 3 * NB, s + 4 * NB, s + 5 * NB, 0, NB, NB); nbody_move(s, s + NB, s + 2 * NB, s + 3 * NB, s + 4 * NB, s + 5 * NB, NB); n += NB * NB / 1e6; } SINK += (uint32_t)s[0]; return n; }
/* millions of numbers put in order: branchy work, like game logic or a compiler */
static void qs(uint32_t *a, int n) { while (n > 24) { uint32_t p = a[n / 2], t; int i = 0, j = n - 1; while (i <= j) { while (a[i] < p) i++; while (a[j] > p) j--; if (i <= j) { t = a[i]; a[i] = a[j]; a[j] = t; i++; j--; } } if (j + 1 < n - i) { qs(a, j + 1); a += i; n -= i; } else { qs(a + i, n - i); n = j + 1; } } for (int i = 1; i < n; i++) { uint32_t v = a[i]; int j = i - 1; while (j >= 0 && a[j] > v) { a[j + 1] = a[j]; j--; } a[j + 1] = v; } }
static double job_sort(double secs) { static __thread uint32_t a[65536]; uint32_t r = 12345 + (uint32_t)(size_t)a; double t = now(), n = 0; while (now() - t < secs) { for (int i = 0; i < 65536; i++) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; a[i] = r; } qs(a, 65536); n += 65536 / 1e6; } SINK += a[100]; return n; }

typedef double (*Job)(double); typedef struct { Job f; double secs, out; } Arg;
static void *run1(void *p) { Arg *a = p; a->out = a->f(a->secs); return 0; }
static double par(Job f, int n, double secs) { pthread_t t[256]; Arg a[256]; double s = 0; if (n > 256) n = 256; for (int i = 0; i < n; i++) { a[i] = (Arg){ f, secs, 0 }; pthread_create(&t[i], 0, run1, &a[i]); } for (int i = 0; i < n; i++) { pthread_join(t[i], 0); s += a[i].out; } return s; }

/* memory: copying between big blocks on every core at once, and how long one random read waits */
static double avail_mb(void) { char b[4096]; if (!slurp("/proc/meminfo", b, 4096)) return 512; char *s = strstr(b, "MemAvailable:"); return s ? atof(s + 13) / 1024 : 512; }
static char *MBUF; static size_t MSZ; static double MSECS;
static void *copier(void *p) { size_t i = (size_t)p, part = MSZ / 2 / NT; char *a = MBUF + i * part, *b = MBUF + MSZ / 2 + i * part; double t = now(), *n = malloc(sizeof(double)); *n = 0; while (now() - t < MSECS) { memcpy(b, a, part); a[0]++; *n += 2.0 * part / 1e9; } return n; }
static double mem_copy(double secs) { MSECS = secs; pthread_t t[256]; double s = 0; for (int i = 0; i < NT; i++) pthread_create(&t[i], 0, copier, (void *)(size_t)i); for (int i = 0; i < NT; i++) { double *r; pthread_join(t[i], (void **)&r); s += *r; free(r); } return s / secs; }
static double mem_wait(double secs) { size_t n = MSZ / 8 / sizeof(uint32_t); if (n > (64u << 20) / 4) n = (64u << 20) / 4; uint32_t *a = (uint32_t *)MBUF, r = 7; for (size_t i = 0; i < n; i++) a[i] = i; for (size_t i = n - 1; i > 0; i--) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; size_t j = r % i, t = a[i]; a[i] = a[j]; a[j] = t; } uint32_t p = 0; long k = 0; double t = now(); while (now() - t < secs) { for (int i = 0; i < 100000; i++) p = a[p]; k += 100000; } SINK += p; return (now() - t) / k * 1e9; }

/* ------------------------------------------------------------ the graphics chip, through OpenGL ES 3 with no screen */
static P egl, gl; static P (*addr)(const char *);
static P get(const char *n) { P p = dlsym(gl, n); if (!p) p = addr(n); return p; }
#define GL(r, n, ...) static r (*n)(__VA_ARGS__);
#define ALL(X) X(const unsigned char *, glGetString, U) X(U, glCreateShader, U) X(void, glShaderSource, U, I, const char **, const I *) X(void, glCompileShader, U) X(void, glGetShaderiv, U, U, I *) X(void, glGetShaderInfoLog, U, I, I *, char *) X(U, glCreateProgram, void) X(void, glAttachShader, U, U) X(void, glLinkProgram, U) X(void, glGetProgramiv, U, U, I *) X(void, glUseProgram, U) \
 X(void, glGenBuffers, I, U *) X(void, glBindBuffer, U, U) X(void, glBufferData, U, long, const void *, U) X(void, glBufferSubData, U, long, long, const void *) X(void, glEnableVertexAttribArray, U) X(void, glVertexAttribPointer, U, I, U, unsigned char, I, const void *) X(void, glVertexAttribDivisor, U, U) X(void, glGenVertexArrays, I, U *) X(void, glBindVertexArray, U) X(I, glGetUniformLocation, U, const char *) X(void, glUniform1f, I, F) X(void, glUniform2f, I, F, F) X(void, glUniform1i, I, I) X(void, glUniformMatrix4fv, I, I, unsigned char, const F *) \
 X(void, glGenFramebuffers, I, U *) X(void, glDeleteFramebuffers, I, const U *) X(void, glBindFramebuffer, U, U) X(void, glGenRenderbuffers, I, U *) X(void, glDeleteRenderbuffers, I, const U *) X(void, glBindRenderbuffer, U, U) X(void, glRenderbufferStorage, U, U, I, I) X(void, glFramebufferRenderbuffer, U, U, U, U) X(U, glCheckFramebufferStatus, U) X(void, glViewport, I, I, I, I) X(void, glEnable, U) X(void, glDisable, U) X(void, glBlendFunc, U, U) X(void, glFrontFace, U) X(void, glClearColor, F, F, F, F) X(void, glClear, U) X(void, glDrawElementsInstanced, U, I, U, const void *, I) X(void, glDrawArrays, U, I, I) \
 X(P, glFenceSync, U, U) X(U, glClientWaitSync, P, U, unsigned long long) X(void, glDeleteSync, P) X(void, glFlush, void) X(void, glFinish, void) X(void, glReadPixels, I, I, I, I, U, U, void *) X(U, glGetError, void) X(void, glGenTextures, I, U *) X(void, glBindTexture, U, U) X(void, glTexImage2D, U, I, I, I, I, I, U, U, const void *) X(void, glGenerateMipmap, U) X(void, glTexParameteri, U, U, I)
ALL(GL)
#undef GL
static const char *VS_OBJ = "#version 300 es\nprecision highp float; layout(location=0) in vec3 p; layout(location=1) in vec4 ip; uniform mat4 m; uniform float t, cols, rows, gap, size; uniform int mode; out vec3 n; out vec3 w; out vec2 uv; flat out vec3 k;\n"
 "void main() { float i = float(gl_InstanceID); if (mode == 1) { vec2 q = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.; w = vec3(q.x * 60., -1.2, q.y * 60.); n = vec3(0, 1, 0); uv = q * 12.; k = vec3(.5, .55, .6); }\n"
 " else if (mode == 2) { n = p; w = p * ip.w + ip.xyz; uv = vec2(atan(p.z, p.x), p.y) * 2.; k = .5 + .5 * cos(vec3(0, 2, 4) + i * .61); }\n"
 " else { float r = mod(i, cols) - cols * .5, c = floor(i / cols) - rows * .5; float h = sin(t * 1.7 + i * .37) * .5 + .5; n = p; w = p * size * (.8 + .3 * sin(i)) + vec3(r * gap, h * 1.4 - .4, c * gap); uv = vec2(atan(p.z, p.x), p.y) * 2.; k = .5 + .5 * cos(vec3(0, 2, 4) + i * .61); } gl_Position = m * vec4(w, 1); }";
static const char *FS_OBJ = "#version 300 es\nprecision highp float; in vec3 n; in vec3 w; in vec2 uv; flat in vec3 k; uniform float t; uniform sampler2D s; out vec4 o;\n"
 "void main() { vec3 N = normalize(n), V = normalize(vec3(sin(t * .2) * 24., 11., cos(t * .2) * 24.) - w); vec3 b = k * (texture(s, uv).rgb * .6 + texture(s, uv * 3.7 + t * .02).rgb * .4); vec3 c = b * .12;\n"
 " for (int i = 0; i < 8; i++) { float a = float(i) * .785 + t * .5; vec3 L = vec3(cos(a) * 11., 4. + sin(a * 2.), sin(a) * 11.) - w; float d = length(L); L /= d; float sp = pow(max(dot(N, normalize(L + V)), 0.), 48.); c += (b * max(dot(N, L), 0.) + sp * .6) * (.5 + .5 * cos(vec3(0, 2, 4) + float(i))) * 14. / (1. + d * d * .35); }\n"
 " float f = exp(-length(w) * .025); o = vec4(pow(mix(vec3(.02, .04, .07), c, f), vec3(.4545)), 1); }";
static const char *VS_QUAD = "#version 300 es\nprecision highp float; uniform float layer; out vec2 uv; void main() { vec2 q = vec2(gl_VertexID & 1, gl_VertexID >> 1); uv = q; gl_Position = vec4(q * 2. - 1., 0, 1); }";
/* a landscape worked out pixel by pixel: hills, shadows and fog, as heavy per pixel as a modern game */
static const char *FS_LAND = "#version 300 es\nprecision highp float; uniform vec2 res; uniform float t; out vec4 o;\n"
 "float h2(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }\n"
 "float n2(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); return mix(mix(h2(i), h2(i + vec2(1, 0)), f.x), mix(h2(i + vec2(0, 1)), h2(i + vec2(1, 1)), f.x), f.y); }\n"
 "float H(vec2 p) { p *= .15; float a = .5, s = 0.; for (int i = 0; i < 6; i++) { s += a * n2(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p; a *= .5; } return s * 9.; }\n"
 "void main() { vec2 uv = (gl_FragCoord.xy * 2. - res) / res.y; vec3 ro = vec3(t * 3., 0., t * 2.); ro.y = H(ro.xz) + 3.5; vec3 rd = normalize(vec3(uv.x, uv.y - .3, 1.4)); float d = .5, hit = -1.;\n"
 " for (int i = 0; i < 110; i++) { vec3 p = ro + rd * d; float h = p.y - H(p.xz); if (h < .01 * d) { hit = d; break; } d += max(h * .45, .02); if (d > 120.) break; }\n"
 " vec3 sky = mix(vec3(.55, .7, .9), vec3(.15, .3, .6), clamp(rd.y * 2., 0., 1.)), c = sky;\n"
 " if (hit > 0.) { vec3 p = ro + rd * hit; vec2 e = vec2(.05, 0); vec3 n = normalize(vec3(H(p.xz - e.xy) - H(p.xz + e.xy), 2. * e.x, H(p.xz - e.yx) - H(p.xz + e.yx))); vec3 L = normalize(vec3(.6, .5, .3)); float sh = 1., s = .3;\n"
 "  for (int j = 0; j < 24; j++) { vec3 q = p + L * s; float hh = q.y - H(q.xz); sh = min(sh, 8. * hh / s); s += clamp(hh, .2, 2.); if (sh < .01) break; } sh = clamp(sh, 0., 1.);\n"
 "  vec3 m = mix(vec3(.35, .3, .2), vec3(.25, .45, .2), smoothstep(.6, .9, n.y)); m = mix(m, vec3(.95), smoothstep(5.5, 7., p.y)); c = m * (max(dot(n, L), 0.) * sh * 1.4 + .25); c = mix(c, sky, 1. - exp(-hit * .012)); }\n"
 " o = vec4(pow(c, vec3(.4545)), 1); }";
/* many see-through layers on top of each other: how fast it can push pixels through memory */
static const char *FS_FILL = "#version 300 es\nprecision highp float; in vec2 uv; uniform float layer, t; uniform sampler2D s; out vec4 o; void main() { vec3 c = texture(s, uv * (1. + layer * .07) + vec2(layer * .013, t * .05)).rgb * (.5 + .5 * cos(vec3(0, 2, 4) + layer)); o = vec4(c, .12); }";

static char GPU_NAME[200]; static int HAVE_GPU;
static U sh(U kind, const char *src) { U s = glCreateShader(kind); I ok; char log[900]; glShaderSource(s, 1, &src, 0); glCompileShader(s); glGetShaderiv(s, 0x8B81, &ok); if (!ok) { glGetShaderInfoLog(s, 900, 0, log); printf("L graphics test couldn't be built: %.200s\n", log); return 0; } return s; }
static U prog(const char *v, const char *f) { U a = sh(0x8B31, v), b = sh(0x8B30, f); if (!a || !b) return 0; U p = glCreateProgram(); I ok; glAttachShader(p, a); glAttachShader(p, b); glLinkProgram(p); glGetProgramiv(p, 0x8B82, &ok); return ok ? p : 0; }
static U P_OBJ, P_LAND, P_FILL, VA, VA_GAME, BO[3], TX, SPH_N; static int W_, H_; static U FB, RB[2];
static void camera(F *m, double t, int w, int h) { F e[3] = { (F)sin(t * .2) * 24, 11, (F)cos(t * .2) * 24 }, l = sqrtf(e[0] * e[0] + e[1] * e[1] + e[2] * e[2]), z[3] = { e[0] / l, e[1] / l, e[2] / l }, q = sqrtf(z[0] * z[0] + z[2] * z[2]), x[3] = { z[2] / q, 0, -z[0] / q }, y[3] = { z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0] };
  F v[16] = { x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, 0, 0, -l, 1 }, f = 1.9f, n = .5f, a = 120, p[16] = { f * h / w, 0, 0, 0, 0, f, 0, 0, 0, 0, (a + n) / (n - a), -1, 0, 0, 2 * a * n / (n - a), 0 };
  for (int c = 0; c < 4; c++) for (int r = 0; r < 4; r++) { m[c * 4 + r] = 0; for (int k = 0; k < 4; k++) m[c * 4 + r] += p[k * 4 + r] * v[c * 4 + k]; } }
static int target(int w, int h) { if (FB) { glDeleteFramebuffers(1, &FB); glDeleteRenderbuffers(2, RB); } glGenFramebuffers(1, &FB); glBindFramebuffer(0x8D40, FB); glGenRenderbuffers(2, RB); glBindRenderbuffer(0x8D41, RB[0]); glRenderbufferStorage(0x8D41, 0x8058, w, h); glFramebufferRenderbuffer(0x8D40, 0x8CE0, 0x8D41, RB[0]); glBindRenderbuffer(0x8D41, RB[1]); glRenderbufferStorage(0x8D41, 0x81A6, w, h); glFramebufferRenderbuffer(0x8D40, 0x8D00, 0x8D41, RB[1]); W_ = w; H_ = h; glViewport(0, 0, w, h); return glCheckFramebufferStatus(0x8D40) == 0x8CD5; }
static int gpu_start(void) {
  if (!(egl = dlopen("libEGL.so.1", RTLD_NOW)) || !(gl = dlopen("libGLESv2.so.2", RTLD_NOW))) { printf("L no graphics parts in the pack\n"); return 0; }
  addr = (P (*)(const char *))dlsym(egl, "eglGetProcAddress"); P (*disp)(U, P, const I *) = (P (*)(U, P, const I *))addr("eglGetPlatformDisplayEXT"); U (*init)(P, I *, I *) = dlsym(egl, "eglInitialize"); U (*api)(U) = dlsym(egl, "eglBindAPI"); P (*mk)(P, P, P, const I *) = dlsym(egl, "eglCreateContext"); U (*cur)(P, P, P, P) = dlsym(egl, "eglMakeCurrent");
  P d = disp ? disp(0x31DD, 0, 0) : 0; if (!d || !init(d, 0, 0)) { printf("L the graphics driver didn't start\n"); return 0; } api(0x30A0); I at[] = { 0x3098, 3, 0x3038 }; P c = mk(d, 0, 0, at); if (!c || !cur(d, 0, 0, c)) { printf("L the graphics chip can't do OpenGL ES 3\n"); return 0; }
#define GL(r, n, ...) n = get(#n); if (!n) { printf("L %s is missing\n", #n); return 0; }
  ALL(GL)
#undef GL
  snprintf(GPU_NAME, 200, "%s", (const char *)glGetString(0x1F01)); if ((strstr(GPU_NAME, "llvmpipe") || strstr(GPU_NAME, "softpipe")) && !getenv("WISP_SOFT")) { printf("L only software drawing (%s), so the graphics tests are left out\n", GPU_NAME); return 0; }
  if (!(P_OBJ = prog(VS_OBJ, FS_OBJ)) || !(P_LAND = prog(VS_QUAD, FS_LAND)) || !(P_FILL = prog(VS_QUAD, FS_FILL))) return 0;
  enum { A = 48, B = 28 }; static F ps[(A + 1) * (B + 1) * 3]; static unsigned short ix[A * B * 6]; int k = 0; for (int j = 0; j <= B; j++) for (int i = 0; i <= A; i++) { double a = i * 2 * M_PI / A, b = j * M_PI / B; ps[k++] = sin(b) * cos(a); ps[k++] = cos(b); ps[k++] = sin(b) * sin(a); } k = 0; for (int j = 0; j < B; j++) for (int i = 0; i < A; i++) { int q = j * (A + 1) + i; int e[6] = { q, q + A + 1, q + 1, q + 1, q + A + 1, q + A + 2 }; for (int u = 0; u < 6; u++) ix[k++] = e[u]; } SPH_N = A * B * 6;
  glGenBuffers(3, BO); glBindBuffer(0x8892, BO[0]); glBufferData(0x8892, sizeof ps, ps, 0x88E4); glBindBuffer(0x8893, BO[1]); glBufferData(0x8893, sizeof ix, ix, 0x88E4);
  glGenVertexArrays(1, &VA); glBindVertexArray(VA); glBindBuffer(0x8892, BO[0]); glEnableVertexAttribArray(0); glVertexAttribPointer(0, 3, 0x1406, 0, 0, 0); glBindBuffer(0x8893, BO[1]);
  glGenVertexArrays(1, &VA_GAME); glBindVertexArray(VA_GAME); glBindBuffer(0x8892, BO[0]); glEnableVertexAttribArray(0); glVertexAttribPointer(0, 3, 0x1406, 0, 0, 0); glBindBuffer(0x8893, BO[1]); glBindBuffer(0x8892, BO[2]); glBufferData(0x8892, 4096 * 16, 0, 0x88E8); glEnableVertexAttribArray(1); glVertexAttribPointer(1, 4, 0x1406, 0, 0, 0); glVertexAttribDivisor(1, 1);
  static unsigned char px[512 * 512 * 4]; U r = 77; for (int i = 0; i < 512 * 512; i++) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; int g = 150 + (((i >> 5) ^ (i >> 14)) & 1) * 60 + (r & 31); px[i * 4] = px[i * 4 + 1] = px[i * 4 + 2] = g; px[i * 4 + 3] = 255; } glGenTextures(1, &TX); glBindTexture(0xDE1, TX); glTexImage2D(0xDE1, 0, 0x8058, 512, 512, 0, 0x1908, 0x1401, px); glGenerateMipmap(0xDE1); glTexParameteri(0xDE1, 0x2801, 0x2703);
  glFrontFace(0x0900); glClearColor(.02, .04, .07, 1); return 1; }
/* one picture of a scene; returns 0 if the driver failed */
enum { S_LIGHTS, S_GEOM, S_LAND, S_FILL, S_GAME };
static int NGAME; static F GAMEPOS[4096 * 4];
static void draw(int s, double t) { F m[16];
  if (s == S_LAND) { glDisable(0x0B71); glDisable(0x0BE2); glDisable(0x0B44); glUseProgram(P_LAND); glUniform2f(glGetUniformLocation(P_LAND, "res"), W_, H_); glUniform1f(glGetUniformLocation(P_LAND, "t"), t); glDrawArrays(5, 0, 4); return; }
  if (s == S_FILL) { glDisable(0x0B71); glDisable(0x0B44); glEnable(0x0BE2); glBlendFunc(0x0302, 0x0303); glUseProgram(P_FILL); I ul = glGetUniformLocation(P_FILL, "layer"); glUniform1f(glGetUniformLocation(P_FILL, "t"), t); glClear(0x4000); for (int l = 0; l < 32; l++) { glUniform1f(ul, l); glDrawArrays(5, 0, 4); } glDisable(0x0BE2); return; }
  glEnable(0x0B71); glEnable(0x0B44); glDisable(0x0BE2); glUseProgram(P_OBJ); camera(m, t, W_, H_); glClear(0x4100); glUniformMatrix4fv(glGetUniformLocation(P_OBJ, "m"), 1, 0, m); glUniform1f(glGetUniformLocation(P_OBJ, "t"), t); I um = glGetUniformLocation(P_OBJ, "mode");
  if (s == S_GAME) { glBindVertexArray(VA_GAME); glBindBuffer(0x8892, BO[2]); glBufferSubData(0x8892, 0, NGAME * 16, GAMEPOS); glUniform1i(um, 2); glDrawElementsInstanced(4, SPH_N, 0x1403, 0, NGAME); }
  else { glBindVertexArray(VA); int n = s == S_GEOM ? 5000 : 500; glUniform1i(um, 0); glUniform1f(glGetUniformLocation(P_OBJ, "cols"), s == S_GEOM ? 100 : 25); glUniform1f(glGetUniformLocation(P_OBJ, "rows"), s == S_GEOM ? 50 : 20); glUniform1f(glGetUniformLocation(P_OBJ, "gap"), s == S_GEOM ? .42f : 1.7f); glUniform1f(glGetUniformLocation(P_OBJ, "size"), s == S_GEOM ? .2f : .65f); glDrawElementsInstanced(4, SPH_N, 0x1403, 0, n); }
  glBindVertexArray(VA); glUniform1i(um, 1); glDrawArrays(5, 0, 4); }
static int cmpd(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }
/* draws a scene for `secs` after a short warm-up; average pictures a second, the slowest 1% and the typical one */
static int run_scene(int s, int w, int h, double secs, double *avg, double *low, double *med) {
  if (getenv("WISP_SOFT")) { w /= 4; h /= 4; }   /* software drawing, for testing only */
  if (!target(w, h)) { printf("L can't draw %dx%d out of sight\n", w, h); return 0; }
  static double ft[100000]; int n = 0, all = 0; double t0 = now(), from = 0, last = 0;
  for (;;) { double t = now(); if (!from && t - t0 >= 1 && all >= 2) { from = t; n = 0; } if (from && t - from >= secs && n >= 3) break; if (!from && t - t0 > 20) break; draw(s, all / 60.0); glFinish(); double e = now(); if (from && n < 100000) ft[n++] = e - (last ? last : e); last = e; all++; }
  double span = now() - from; *avg = n / span; qsort(ft, n, sizeof(double), cmpd); int w1 = n / 100 > 0 ? n / 100 : 1; double sl = 0; for (int i = n - w1; i < n; i++) sl += ft[i]; *low = w1 / sl; *med = 1 / ft[n / 2]; if (!isfinite(*low)) *low = *avg; if (!isfinite(*med)) *med = *avg;
  if (getenv("WISP_SHOT")) { char p[300]; snprintf(p, 300, "%s/scene%d-%d.ppm", getenv("WISP_SHOT"), s, w); unsigned char *b = malloc((size_t)w * h * 4); glReadPixels(0, 0, w, h, 0x1908, 0x1401, b); FILE *o = fopen(p, "wb"); if (o) { fprintf(o, "P6 %d %d 255\n", w, h); for (int y = h - 1; y >= 0; y--) for (int x = 0; x < w; x++) fwrite(b + ((size_t)y * w + x) * 4, 1, 3, o); fclose(o); } free(b); }
  /* a broken driver can be very quick at drawing nothing */
  static unsigned char b[64 * 64 * 4]; glReadPixels(w / 2 - 32, h / 2 - 32, 64, 64, 0x1908, 0x1401, b); long lit = 0; for (int i = 0; i < 64 * 64; i++) lit += b[i * 4] + b[i * 4 + 1] + b[i * 4 + 2] > 60; if (glGetError() || lit < 64) { printf("L the picture came out wrong, so this result is left out\n"); return 0; } return 1; }

/* the game test: all cores move the bodies, then the graphics chip draws them, every picture, like a real game */
enum { NG = 2048 }; static F G[NG * 6];
typedef struct { int a, b; } Range; static void *gwork(void *p) { Range *r = p; nbody_step(G, G + NG, G + 2 * NG, G + 3 * NG, G + 4 * NG, G + 5 * NG, r->a, r->b, NG); return 0; }
/* Like a real game, the processor works out the next picture while the graphics chip draws this one, so neither waits
   (if each waited for the other, the graphics chip would idle half the time and slow its clock right down). */
static void game_step(void) { pthread_t th[256]; Range rg[256]; int n = NT; for (int i = 0; i < n; i++) { rg[i] = (Range){ NG * i / n, NG * (i + 1) / n }; pthread_create(&th[i], 0, gwork, &rg[i]); } for (int i = 0; i < n; i++) pthread_join(th[i], 0); nbody_move(G, G + NG, G + 2 * NG, G + 3 * NG, G + 4 * NG, G + 5 * NG, NG);
  for (int i = 0; i < NG; i++) { GAMEPOS[i * 4] = G[i]; GAMEPOS[i * 4 + 1] = G[NG + i] * .5f + 3; GAMEPOS[i * 4 + 2] = G[2 * NG + i]; GAMEPOS[i * 4 + 3] = .22f; } NGAME = NG; }
static double game_frame(double t, double *cpu_ms) { double a = now(); draw(S_GAME, t); P f = glFenceSync(0x9117, 0); glFlush(); double c = now(); game_step(); *cpu_ms = (now() - c) * 1e3; glClientWaitSync(f, 1, 10000000000ull); glDeleteSync(f); return now() - a; }

/* the long run: every core busy, the graphics chip drawing the landscape non-stop; watch what slows down as it heats up */
static volatile int STOP; static volatile double WORK[256];
static void *burner(void *p) { int i = (int)(size_t)p; static __thread F s[NB * 6]; nbody_init(s, NB); while (!STOP) { nbody_step(s, s + NB, s + 2 * NB, s + 3 * NB, s + 4 * NB, s + 5 * NB, 0, NB, NB); nbody_move(s, s + NB, s + 2 * NB, s + 3 * NB, s + 4 * NB, s + 5 * NB, NB); WORK[i] += NB * NB / 1e6; } return 0; }

static const char *grade(double f) { return f >= 60 ? "smooth" : f >= 30 ? "playable" : f >= 15 ? "slow" : "too slow"; }
static void info_line(const char *key, const char *p) { char b[256]; if (!slurp(p, b, 256)) return; b[strcspn(b, "\n")] = 0; js(",\"%s\":", key); jstr(b); }

int main(int argc, char **argv) {
  setvbuf(stdout, 0, _IOLBF, 0); QUICK = argc > 1 && !strcmp(argv[1], "quick"); NT = sysconf(_SC_NPROCESSORS_ONLN); if (NT < 1) NT = 1; if (NT > 256) NT = 256;
  double long_s = argc > 2 ? atof(argv[2]) : QUICK ? 60 : 300; if (long_s < 10) long_s = 10;
  double c1 = QUICK ? 2 : 4, cn = QUICK ? 3 : 5, gs = QUICK ? 3 : 6, mem_s = QUICK ? 1.5 : 3;
  T0 = now(); find_temp(); on_mains(); pkg_watts();
  PLAN = 3 * c1 + 3 * cn + 2 * mem_s + 9 * (gs + 1) + (gs + 1) + long_s + 2;
  J = malloc(JC = 1 << 16); JN = 0; js("{\"tool\":\"wispbench\",\"version\":2,\"mode\":\"%s\",\"threads\":%d", QUICK ? "quick" : "full", NT);
  { char b[8192]; if (slurp("/proc/cpuinfo", b, 8192)) { char *s = strstr(b, "model name"); if (s && (s = strchr(s, ':'))) { s += 2; s[strcspn(s, "\n")] = 0; js(",\"cpu\":"); jstr(s); printf("L %s, %d threads\n", s, NT); } } }
  info_line("pc", "/sys/class/dmi/id/product_name"); info_line("maker", "/sys/class/dmi/id/sys_vendor"); info_line("kernel", "/proc/sys/kernel/osrelease"); info_line("governor", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor");
  js(",\"memory_mb\":%.0f,\"plugged_in\":%d,\"battery_pct\":%d,\"start_temp_c\":%.1f", avail_mb(), on_mains(), bat_pct(), temp_c());
  if (num("/sys/class/powercap/intel-rapl:0/energy_uj") < 0) printf("L chip power can't be read on this PC\n");
  pthread_t smp; pthread_create(&smp, 0, sampler, 0); usleep(200000);
  js(",\"results\":{");

  /* 1. one core */
  progress(0, "One core: hashing"); stage("one core"); result("cpu1_hash", job_hash(c1) / c1, "MB/s", "One core: hashing"); progress(c1, "One core: physics");
  result("cpu1_phys", job_phys(c1) / c1, "M/s", "One core: physics"); progress(c1, "One core: sorting"); result("cpu1_sort", job_sort(c1) / c1, "M/s", "One core: sorting"); progress(c1, "All cores: hashing");
  /* 2. every core */
  stage("all cores"); result("cpun_hash", par(job_hash, NT, cn) / cn, "MB/s", "All cores: hashing"); progress(cn, "All cores: physics");
  result("cpun_phys", par(job_phys, NT, cn) / cn, "M/s", "All cores: physics"); progress(cn, "All cores: sorting"); result("cpun_sort", par(job_sort, NT, cn) / cn, "M/s", "All cores: sorting"); progress(cn, "Memory");
  /* 3. memory */
  stage("memory"); double am = avail_mb(); MSZ = (size_t)(am / 4 > 1024 ? 1024 : am / 4 < 64 ? 64 : am / 4) << 20; MBUF = malloc(MSZ); if (MBUF) { memset(MBUF, 1, MSZ); result("mem_copy", mem_copy(mem_s), "GB/s", "Memory: copying"); progress(mem_s, "Memory: waiting"); result("mem_wait", mem_wait(mem_s), "ns", "Memory: one random read"); progress(mem_s, "Graphics"); }
  /* 4. graphics */
  HAVE_GPU = gpu_start(); if (!HAVE_GPU) PLAN -= 10 * (gs + 1); if (HAVE_GPU) { js("},\"gpu\":"); jstr(GPU_NAME); js(",\"results2\":{"); nres = 0; printf("L graphics chip: %s\n", GPU_NAME); }
  double fps_land[4] = { -1, -1, -1, -1 }, game_fps = -1; static const int RES[4][2] = { { 1280, 720 }, { 1920, 1080 }, { 2560, 1440 }, { 3840, 2160 } }; static const char *RN[4] = { "720p", "1080p", "1440p", "4K" };
  struct { int s; const char *key, *name; } SC[3] = { { S_LIGHTS, "gpu_lights", "3D: shapes and lights, 1080p" }, { S_GEOM, "gpu_geom", "3D: 7 million triangles, 1080p" }, { S_FILL, "gpu_fill", "3D: 32 see-through layers, 1080p" } };
  if (HAVE_GPU) { stage("graphics");
    for (int i = 0; i < 3; i++) { progress(0, SC[i].name); double a, l, m; if (run_scene(SC[i].s, 1920, 1080, gs, &a, &l, &m)) { char k[64]; result(SC[i].key, a, "fps", SC[i].name); snprintf(k, 64, "%s_low", SC[i].key); result(k, l, "fps", "  slowest 1%"); } progress(gs + 1, ""); }
    for (int r = 0; r < 4; r++) { char k[64], n[96]; snprintf(n, 96, "3D: landscape, %s", RN[r]); progress(0, n); double a, l, m; if (run_scene(S_LAND, RES[r][0], RES[r][1], r == 3 ? gs / 2 + 1 : gs, &a, &l, &m)) { fps_land[r] = a; snprintf(k, 64, "gpu_land_%s", RN[r]); result(k, a, "fps", n); snprintf(k, 64, "gpu_land_%s_low", RN[r]); result(k, l, "fps", "  slowest 1%"); } progress(gs + 1, ""); }
    /* 5. a game: both at once, every picture */
    stage("game"); progress(0, "Game test: physics on every core, drawn at 1080p"); nbody_init(G, NG); target(1920, 1080); game_step(); static double ft[100000]; double cpu_sum = 0, t0 = now(); int n = 0; while (now() - t0 < gs + 1 && n < 100000) { double cm; ft[n] = game_frame(n / 60.0, &cm); if (now() - t0 > 1) cpu_sum += cm; else { n = 0; cpu_sum = 0; continue; } n++; }
    if (n > 2) { double s = 0; for (int i = 0; i < n; i++) s += ft[i]; game_fps = n / s; qsort(ft, n, sizeof(double), cmpd); int w1 = n / 100 > 0 ? n / 100 : 1; double sl = 0; for (int i = n - w1; i < n; i++) sl += ft[i]; result("game_fps", game_fps, "fps", "Game test: physics + drawing, 1080p"); result("game_fps_low", w1 / sl, "fps", "  slowest 1%"); result("game_cpu_ms", cpu_sum / n, "ms", "  processor part of each picture"); } progress(gs + 1, ""); }

  /* 6. the long run */
  stage("long run"); { char w[80]; snprintf(w, 80, "Long run: everything flat out for %.0f s", long_s); progress(0, w); }
  STOP = 0; pthread_t bt[256]; int nb = HAVE_GPU && NT > 1 ? NT - 1 : NT; for (int i = 0; i < nb; i++) { WORK[i] = 0; pthread_create(&bt[i], 0, burner, (void *)(size_t)i); }
  if (HAVE_GPU) target(1920, 1080);
  enum { MAXW = 200 }; double wfps[MAXW], wcpu[MAXW], wmhz[MAXW], wtemp[MAXW], wpw[MAXW]; int nw = 0; double win = long_s / 60 < 2 ? 2 : long_s / 60, t0 = now(), wt = t0, prev = 0; int frames = 0;
  while (now() - t0 < long_s) { if (HAVE_GPU) { draw(S_LAND, (now() - t0)); glFinish(); frames++; } else usleep(50000);
    double t = now(); if (t - wt >= win && nw < MAXW) { double s = 0; for (int i = 0; i < nb; i++) s += WORK[i]; wfps[nw] = frames / (t - wt); wcpu[nw] = (s - prev) / (t - wt); prev = s; Sample *q = NS ? &SAM[NS - 1] : 0; wmhz[nw] = q ? q->mhz : -1; wtemp[nw] = q ? q->temp : -1; wpw[nw] = q ? (q->pw > 0 ? q->pw : q->bw) : -1;
      if (nw % (int)fmax(1, 15 / win) == 0) { char b[200]; int k = snprintf(b, 200, "L %3.0f s: processor %.0f M/s", t - t0, wcpu[nw]); if (HAVE_GPU) k += snprintf(b + k, 200 - k, ", graphics %.1f fps", wfps[nw]); if (wmhz[nw] > 0) k += snprintf(b + k, 200 - k, ", %.0f MHz", wmhz[nw]); if (wtemp[nw] > 0) k += snprintf(b + k, 200 - k, ", %.0f C", wtemp[nw]); if (wpw[nw] > 0) snprintf(b + k, 200 - k, ", %.0f W", wpw[nw]); printf("%s\n", b); }
      nw++; frames = 0; wt = t; progress(win, "Long run"); } }
  STOP = 1; for (int i = 0; i < nb; i++) pthread_join(bt[i], 0);
  if (nw >= 2) { int k = nw / 4 > 0 ? nw / 4 : 1; double c0 = fmax(wcpu[0], wcpu[1]) * k, c9 = 0, g0 = fmax(wfps[0], wfps[1]) * k, g9 = 0; for (int i = 0; i < k; i++) { c9 += wcpu[nw - 1 - i]; g9 += wfps[nw - 1 - i]; } result("long_cpu_start", c0 / k, "M/s", "Long run: processor at the start"); result("long_cpu_end", c9 / k, "M/s", "Long run: processor at the end"); result("long_cpu_drop", fmax(0, 100 * (1 - c9 / c0)), "%", "  slowed down by");
    if (HAVE_GPU) { result("long_gpu_start", g0 / k, "fps", "Long run: graphics at the start"); result("long_gpu_end", g9 / k, "fps", "Long run: graphics at the end"); result("long_gpu_drop", fmax(0, 100 * (1 - g9 / g0)), "%", "  slowed down by"); } }
  /* scores: processor 1000 = the PC Wisp is built on; graphics 1000 = 60 pictures a second at 1080p */
  { static const double cr[6] = { 252, 530, 16.8, 500, 1073, 34 }; double l = 0; int k = 0; for (int i = 0; i < 6; i++) if (CV[i] > 0) { l += log(CV[i] / cr[i]); k++; } if (k) result("score_cpu", round(exp(l / k) * 1000), "", "Processor score (1000 = Wisp's build PC)");
    if (HAVE_GPU) { double g[5] = { GV[0], GV[1], GV[2], fps_land[1], game_fps }; l = 0; k = 0; for (int i = 0; i < 5; i++) if (g[i] > 0) { l += log(g[i] / 60); k++; } if (k) result("score_gpu", round(exp(l / k) * 1000), "", "Graphics score (1000 = 60 fps at 1080p)"); } }
  js("},\"long_run\":["); for (int i = 0; i < nw; i++) js("%s{\"cpu\":%.1f,\"fps\":%.2f,\"mhz\":%.0f,\"temp\":%.1f,\"watts\":%.1f}", i ? "," : "", wcpu[i], HAVE_GPU ? wfps[i] : -1, wmhz[i], wtemp[i], wpw[i]); js("]");
  QUIT_SAMPLER = 1; pthread_join(smp, 0);

  /* sensors, stage by stage */
  js(",\"stages\":{"); printf("L\nL %-12s %8s %8s %8s %8s\n", "Stage", "MHz", "Peak C", "Chip W", "Batt W");
  for (int s = 0; s < NSTAGE; s++) { double mhz, tm, pw, bw, gm; stage_stats(s, &mhz, &tm, &pw, &bw, &gm); js("%s\"%s\":{\"mhz\":%.0f,\"peak_temp\":%.1f,\"chip_watts\":%.1f,\"battery_watts\":%.1f,\"gpu_mhz\":%.0f}", s ? "," : "", STAGES[s], mhz, tm, pw, bw, gm); char v[4][16]; double x[4] = { mhz, tm, pw, bw }; for (int i = 0; i < 4; i++) { if (x[i] > 0) snprintf(v[i], 16, i < 2 ? "%.0f" : "%.1f", x[i]); else strcpy(v[i], "-"); } printf("L %-12s %8s %8s %8s %8s\n", STAGES[s], v[0], v[1], v[2], v[3]); }
  js("},\"samples\":["); for (int i = 0; i < NS; i++) js("%s[%.1f,%.0f,%.1f,%.0f,%.1f,%.1f,%d,%d]", i ? "," : "", SAM[i].t, SAM[i].mhz, SAM[i].temp, SAM[i].gmhz, SAM[i].pw, SAM[i].bw, SAM[i].ac, SAM[i].stage); js("],\"sample_columns\":[\"seconds\",\"cpu_mhz\",\"temp_c\",\"gpu_mhz\",\"chip_watts\",\"battery_watts\",\"plugged_in\",\"stage\"]");

  /* what it is good for, by the landscape test (the heaviest) and the game test */
  if (HAVE_GPU) { js(",\"guide\":{"); printf("L\nL How heavy 3D runs (landscape test):\n"); for (int r = 0; r < 4; r++) if (fps_land[r] > 0) { js("%s\"%s\":\"%s\"", r ? "," : "", RN[r], grade(fps_land[r])); printf("L   %-6s %6.1f fps  %s\n", RN[r], fps_land[r], grade(fps_land[r])); } js("}"); if (game_fps > 0) printf("L   Game test %.1f fps  %s\n", game_fps, grade(game_fps)); }
  js(",\"seconds\":%.0f}", now() - T0); printf("P 100 Done\n@json\n"); fwrite(J, 1, JN, stdout); printf("\n"); return 0; }
