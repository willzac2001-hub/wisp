/* Wisp's graphics test: draws a moving 3D scene at 1920 x 1080 where nobody sees it, and counts pictures a second.
   It runs inside the full browser's pack, which has the drivers. Prints: ok <pictures a second> <name of the graphics chip>
   Usage: gputest [seconds] [file to save a picture to] */
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <time.h>
typedef void *P; typedef unsigned U; typedef int I; typedef float F;
static P egl, gl; static P (*addr)(const char *);
static P get(const char *n) { P p = dlsym(gl, n); if (!p) p = addr(n); if (!p) { printf("no %s is missing\n", n); exit(2); } return p; }
#define GL(r, n, ...) static r (*n)(__VA_ARGS__);
#define ALL(X) X(const unsigned char *, glGetString, U) X(U, glCreateShader, U) X(void, glShaderSource, U, I, const char **, const I *) X(void, glCompileShader, U) X(void, glGetShaderiv, U, U, I *) X(void, glGetShaderInfoLog, U, I, I *, char *) X(U, glCreateProgram, void) X(void, glAttachShader, U, U) X(void, glLinkProgram, U) X(void, glGetProgramiv, U, U, I *) X(void, glUseProgram, U) \
 X(void, glGenBuffers, I, U *) X(void, glBindBuffer, U, U) X(void, glBufferData, U, long, const void *, U) X(void, glEnableVertexAttribArray, U) X(void, glVertexAttribPointer, U, I, U, unsigned char, I, const void *) X(void, glGenVertexArrays, I, U *) X(void, glBindVertexArray, U) X(I, glGetUniformLocation, U, const char *) X(void, glUniform1f, I, F) X(void, glUniform1i, I, I) X(void, glUniformMatrix4fv, I, I, unsigned char, const F *) \
 X(void, glGenFramebuffers, I, U *) X(void, glBindFramebuffer, U, U) X(void, glGenRenderbuffers, I, U *) X(void, glBindRenderbuffer, U, U) X(void, glRenderbufferStorage, U, U, I, I) X(void, glFramebufferRenderbuffer, U, U, U, U) X(U, glCheckFramebufferStatus, U) X(void, glViewport, I, I, I, I) X(void, glEnable, U) X(void, glFrontFace, U) X(void, glClearColor, F, F, F, F) X(void, glClear, U) X(void, glDrawElementsInstanced, U, I, U, const void *, I) X(void, glDrawArrays, U, I, I) \
 X(P, glFenceSync, U, U) X(U, glClientWaitSync, P, U, unsigned long long) X(void, glDeleteSync, P) X(void, glFlush, void) X(void, glFinish, void) X(void, glReadPixels, I, I, I, I, U, U, void *) X(U, glGetError, void) X(void, glGenTextures, I, U *) X(void, glBindTexture, U, U) X(void, glTexImage2D, U, I, I, I, I, I, U, U, const void *) X(void, glGenerateMipmap, U) X(void, glTexParameteri, U, U, I)
ALL(GL)
#undef GL
#define W 1920
#define H 1080
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static const char *VS = "#version 300 es\nprecision highp float; layout(location=0) in vec3 p; uniform mat4 m; uniform float t; uniform int floor_; out vec3 n; out vec3 w; out vec2 uv; flat out vec3 k;\n"
 "void main() { if (floor_ == 1) { vec2 q = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.; w = vec3(q.x * 60., -1.2, q.y * 60.); n = vec3(0, 1, 0); uv = q * 12.; k = vec3(.5, .55, .6); }\n"
 " else { float i = float(gl_InstanceID); float r = mod(i, 25.) - 12., c = floor(i / 25.) - 10.; float h = sin(t * 1.7 + i * .37) * .5 + .5; n = p; w = p * (.55 + .2 * sin(i)) + vec3(r * 1.7, h * 1.4 - .4, c * 1.7); uv = vec2(atan(p.z, p.x), p.y) * 2.; k = .5 + .5 * cos(vec3(0, 2, 4) + i * .61); } gl_Position = m * vec4(w, 1); }";
static const char *FS = "#version 300 es\nprecision highp float; in vec3 n; in vec3 w; in vec2 uv; flat in vec3 k; uniform float t; uniform sampler2D s; out vec4 o;\n"
 "void main() { vec3 N = normalize(n), V = normalize(vec3(sin(t * .2) * 24., 11., cos(t * .2) * 24.) - w); vec3 b = k * (texture(s, uv).rgb * .6 + texture(s, uv * 3.7 + t * .02).rgb * .4); vec3 c = b * .12;\n"
 " for (int i = 0; i < 8; i++) { float a = float(i) * .785 + t * .5; vec3 L = vec3(cos(a) * 11., 4. + sin(a * 2.), sin(a) * 11.) - w; float d = length(L); L /= d; float sp = pow(max(dot(N, normalize(L + V)), 0.), 48.); c += (b * max(dot(N, L), 0.) + sp * .6) * (.5 + .5 * cos(vec3(0, 2, 4) + float(i))) * 14. / (1. + d * d * .35); }\n"
 " float f = exp(-length(w) * .025); o = vec4(pow(mix(vec3(.02, .04, .07), c, f), vec3(.4545)), 1); }";
static U shader(U kind, const char *src) { U s = glCreateShader(kind); I ok; char log[900]; glShaderSource(s, 1, &src, 0); glCompileShader(s); glGetShaderiv(s, 0x8B81, &ok); if (!ok) { glGetShaderInfoLog(s, 900, 0, log); printf("no its driver couldn't build the test\n"); fprintf(stderr, "%s\n", log); exit(2); } return s; }
static void camera(F *m, double t) { /* looking at the middle from a slowly circling place */
  F e[3] = { (F)sin(t * .2) * 24, 11, (F)cos(t * .2) * 24 }, l = sqrtf(e[0] * e[0] + e[1] * e[1] + e[2] * e[2]), z[3] = { e[0] / l, e[1] / l, e[2] / l }, q = sqrtf(z[0] * z[0] + z[2] * z[2]), x[3] = { z[2] / q, 0, -z[0] / q }, y[3] = { z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0] };
  F v[16] = { x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, 0, 0, -l, 1 }, f = 1.9f, n = .5f, a = 120, p[16] = { f * H / W, 0, 0, 0, 0, f, 0, 0, 0, 0, (a + n) / (n - a), -1, 0, 0, 2 * a * n / (n - a), 0 };
  for (int c = 0; c < 4; c++) for (int r = 0; r < 4; r++) { m[c * 4 + r] = 0; for (int k = 0; k < 4; k++) m[c * 4 + r] += p[k * 4 + r] * v[c * 4 + k]; } }
int main(int n, char **v) {
  double secs = n > 1 ? atof(v[1]) : 4; setvbuf(stdout, 0, _IOLBF, 0);
  if (!(egl = dlopen("libEGL.so.1", RTLD_NOW)) || !(gl = dlopen("libGLESv2.so.2", RTLD_NOW))) { printf("no the graphics parts are missing\n"); return 2; }
  addr = (P (*)(const char *))dlsym(egl, "eglGetProcAddress"); P (*disp)(U, P, const I *) = (P (*)(U, P, const I *))addr("eglGetPlatformDisplayEXT"); U (*init)(P, I *, I *) = dlsym(egl, "eglInitialize"); U (*api)(U) = dlsym(egl, "eglBindAPI"); P (*mk)(P, P, P, const I *) = dlsym(egl, "eglCreateContext"); U (*cur)(P, P, P, P) = dlsym(egl, "eglMakeCurrent");
  P d = disp ? disp(0x31DD, 0, 0) : 0; if (!d || !init(d, 0, 0)) { printf("no its driver didn't start\n"); return 2; } api(0x30A0); I at[] = { 0x3098, 3, 0x3038 }; P c = mk(d, 0, 0, at); if (!c || !cur(d, 0, 0, c)) { printf("no it can't do OpenGL ES 3\n"); return 2; }
#define GL(r, n, ...) n = get(#n);
  ALL(GL)
  char name[200]; snprintf(name, 200, "%s", (const char *)glGetString(0x1F01)); if (strstr(name, "llvmpipe") || strstr(name, "softpipe") || strstr(name, "swrast")) { printf("soft %s\n", name); if (!getenv("WISP_SOFT")) return 3; }
  U pr = glCreateProgram(); I ok; glAttachShader(pr, shader(0x8B31, VS)); glAttachShader(pr, shader(0x8B30, FS)); glLinkProgram(pr); glGetProgramiv(pr, 0x8B82, &ok); if (!ok) { printf("no its driver couldn't build the test\n"); return 2; } glUseProgram(pr);
  enum { A = 40, B = 24 }; static F ps[(A + 1) * (B + 1) * 3]; static unsigned short ix[A * B * 6]; int k = 0; for (int j = 0; j <= B; j++) for (int i = 0; i <= A; i++) { double a = i * 2 * M_PI / A, b = j * M_PI / B; ps[k++] = sin(b) * cos(a); ps[k++] = cos(b); ps[k++] = sin(b) * sin(a); } k = 0; for (int j = 0; j < B; j++) for (int i = 0; i < A; i++) { int q = j * (A + 1) + i; int e[6] = { q, q + A + 1, q + 1, q + 1, q + A + 1, q + A + 2 }; for (int u = 0; u < 6; u++) ix[k++] = e[u]; }
  U va, bo[2], fb, rb[2], tx; glGenVertexArrays(1, &va); glBindVertexArray(va); glGenBuffers(2, bo); glBindBuffer(0x8892, bo[0]); glBufferData(0x8892, sizeof ps, ps, 0x88E4); glEnableVertexAttribArray(0); glVertexAttribPointer(0, 3, 0x1406, 0, 0, 0); glBindBuffer(0x8893, bo[1]); glBufferData(0x8893, sizeof ix, ix, 0x88E4);
  static unsigned char px[512 * 512 * 4]; U r = 77; for (int i = 0; i < 512 * 512; i++) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; int g = 150 + (((i >> 5) ^ (i >> 14)) & 1) * 60 + (r & 31); px[i * 4] = px[i * 4 + 1] = px[i * 4 + 2] = g; px[i * 4 + 3] = 255; } glGenTextures(1, &tx); glBindTexture(0xDE1, tx); glTexImage2D(0xDE1, 0, 0x8058, 512, 512, 0, 0x1908, 0x1401, px); glGenerateMipmap(0xDE1); glTexParameteri(0xDE1, 0x2801, 0x2703);
  glGenFramebuffers(1, &fb); glBindFramebuffer(0x8D40, fb); glGenRenderbuffers(2, rb); glBindRenderbuffer(0x8D41, rb[0]); glRenderbufferStorage(0x8D41, 0x8058, W, H); glFramebufferRenderbuffer(0x8D40, 0x8CE0, 0x8D41, rb[0]); glBindRenderbuffer(0x8D41, rb[1]); glRenderbufferStorage(0x8D41, 0x81A6, W, H); glFramebufferRenderbuffer(0x8D40, 0x8D00, 0x8D41, rb[1]); if (glCheckFramebufferStatus(0x8D40) != 0x8CD5) { printf("no it can't draw out of sight\n"); return 2; }
  glViewport(0, 0, W, H); glEnable(0x0B71); glEnable(0x0B44); glFrontFace(0x0900); glClearColor(.02, .04, .07, 1); I um = glGetUniformLocation(pr, "m"), ut = glGetUniformLocation(pr, "t"), uf = glGetUniformLocation(pr, "floor_"); P f[2] = { 0, 0 }; double t0 = now(), from = 0; int done = 0, all = 0;
  for (;;) { double t = now() - t0; if (!from && t >= 1 && all >= 3) { from = now(); done = 0; } if (from && now() - from >= secs && done >= 3) break; F m[16]; double at_ = all / 60.0; camera(m, at_); glClear(0x4100); glUniformMatrix4fv(um, 1, 0, m); glUniform1f(ut, at_);
    glUniform1i(uf, 0); glDrawElementsInstanced(4, A * B * 6, 0x1403, 0, 500); glUniform1i(uf, 1); glDrawArrays(5, 0, 4);
    P s = glFenceSync(0x9117, 0); glFlush(); if (f[1]) { if (glClientWaitSync(f[1], 1, 10000000000ull) == 0x911B) { printf("no it stopped answering\n"); return 2; } glDeleteSync(f[1]); } f[1] = f[0]; f[0] = s; done++; all++; }
  double fps = done / (now() - from); glFinish();
  /* Make sure something was really drawn: a broken driver can be very quick at drawing nothing. */
  unsigned char *b = malloc(W * H * 4); memset(b, 0, W * H * 4); glReadPixels(0, 0, W, H, 0x1908, 0x1401, b); long lit = 0; for (long i = 0; i < W * H; i++) lit += b[i * 4] + b[i * 4 + 1] + b[i * 4 + 2] > 150; if (glGetError() || lit < W * H / 10) { printf("no it drew the wrong picture\n"); return 2; }
  if (n > 2) { FILE *o = fopen(v[2], "wb"); fprintf(o, "P6 %d %d 255\n", W, H); for (int y = H - 1; y >= 0; y--) for (int x = 0; x < W; x++) fwrite(b + (y * W + x) * 4, 1, 3, o); fclose(o); }
  printf("ok %.2f %s\n", fps, name); return 0; }
