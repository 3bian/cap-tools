/* Every kind of form the parse pass writes (task 13.2 goldens). */
typedef unsigned long size_t;
typedef struct list { struct list *next; int value; } list;
enum color { RED, GREEN = 2, BLUE };
union number { int i; double d; };
struct flags { unsigned ready : 1; unsigned : 3; int __attribute__((aligned(8))) wide; };
extern int counter;
static _Thread_local int per_thread = -1;
_Alignas(16) char buffer[64] = "hi\n";
const char *names[] = { [0] = "zero", [2 ... 3] = "many", };
struct point { int x, y; } origin = { .y = 2, .x = 1 };
__attribute__((noreturn)) void stop(int code);
static inline int add(int a, int b) { return a + b; }
_Static_assert(sizeof(int) == 4, "int is four bytes");
__int128 big = 0x7fffffffffffffff;
unsigned long long huge = 18446744073709551615u;
float f = 1.5f;
long double ld = 1e10L;
double hex = 0x1p-3;
int wide = L'x' + u'y' + 'a';
const int *wstr = L"wide";

int sum(list *l, int (*pick)(int), ...) {
    int total = 0, n;
    for (n = 0; l != 0; l = l->next, n++) {
        if (!pick) continue;
        total += pick(l->value) << 1;
    }
    while (total > 100) total /= 2;
    do { total--; } while (total & 1);
    switch (total) {
    case 0: return 0;
    case 1 ... 9: break;
    default: total = ~total;
    }
    goto done;
done:
    total = total ? : -1;
    {
        void *p = &&done;
        size_t s = sizeof(struct point) + _Alignof(double) + sizeof total;
        total = (int)s + ({ int t = 3; t * 2; }) + (struct point){ 1, 2 }.x;
    }
    __asm__ volatile ("nop" : "=r"(n) : [in] "r"(total) : "memory");
    return total == 0 || n != 1 && *names[0] >= 'a';
}
