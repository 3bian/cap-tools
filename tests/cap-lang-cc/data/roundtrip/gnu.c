/* Round trip (task 13.6): GNU extensions (task 13.4). */
int dispatch(int i) {
    static void *table[] = { &&zero, &&one, &&two };
    int r = 0;
    goto *table[i];
zero:
    r = 10;
    goto done;
one:
    r = 20;
    goto done;
two:
    r = 30;
done:
    return r;
}

int jump(int x) {
    asm goto("" : : : : out);
    return x;
out:
    return -x;
}

int add_asm(int a, int b) {
    int r;
    __asm__ volatile("add %0, %1, %2" : "=r"(r) : "r"(a), [bb] "r"(b) : "memory");
    return r;
}

int expressions(int a, int *p) {
    int m = ({ int t = a * 2; t + 1; });
    int e = a ?: 5;
    int *q = p ?: &m;
    int g = _Generic(a, int: 1, long: 2, default: 3);
    struct pair { int x; int y; } c = (struct pair){ 3, 4 };
    int z = c.y;
    int arr[8] = { [0 ... 3] = 1, [5] = 2 };
    if (__builtin_expect(a > 3, 0)) e++;
    return m + e + *q + g + z + arr[2] + __builtin_offsetof(struct { char c; int i; }, i);
}

int main(void) {
    int v = 2;
    return dispatch(1) + jump(3) + expressions(4, &v);
}
