/* Round trip (task 13.6): pointers, arrays, function pointers and
   library calls. */
typedef unsigned long size_t;
void *memcpy(void *to, const void *from, size_t n);
void *malloc(size_t n);
void free(void *p);
size_t strlen(const char *s);
int printf(const char *format, ...);

static int twice(int x) { return x * 2; }
static int square(int x) { return x * x; }

int apply(int (*f)(int), int v) { return f(v); }

int sum(const int *p, int n) {
    int s = 0;
    const int *end = p + n;
    while (p < end) s += *p++;
    return s;
}

long span(char *a, char *b) { return b - a; }

int main(void) {
    int a[6] = { 1, 2, 3, 4, 5, 6 };
    int b[6];
    memcpy(b, a, sizeof a);
    int *p = &b[2];
    p[1] = 9;
    *(p - 1) = 7;
    char *s = malloc(8);
    if (s == 0) return 1;
    s[0] = 'o';
    s[1] = 'k';
    s[2] = 0;
    int (*fs[2])(int) = { twice, square };
    int r = apply(fs[1], 3) + apply(twice, sum(b, 6)) + (int)strlen(s) + (int)span(s, s + 2);
    printf("%d %s\n", r, s);
    free(s);
    return r & 0x7f;
}
