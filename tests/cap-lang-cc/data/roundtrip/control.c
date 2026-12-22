/* Round trip (task 13.6): statements, loops, switches, gotos and the
   operators. */
int collatz(unsigned int n) {
    int steps = 0;
    while (n != 1) {
        if (n % 2 == 0)
            n = n / 2;
        else
            n = 3 * n + 1;
        steps++;
    }
    return steps;
}

int loops(int n) {
    int s = 0;
    for (int i = 0; i < n; i++) {
        if (i == 3) continue;
        if (i > 8) break;
        for (int j = n; j > 0; --j) s += i ^ j;
    }
    int k = 0;
    do {
        k += 2;
        if (k == 4) continue;
    } while (k < n);
    for (;;) {
        if (s > 100) break;
        s = s * 2 + 1;
    }
    return s + k;
}

int classify(int c) {
    int r = 0;
    switch (c) {
    case 0:
        r = 1;
        break;
    case 1:
    case 2:
        r = 2;
    case 3:
        r += 3;
        break;
    default:
        r = -1;
    }
    return r;
}

int jumps(int n) {
    int i = 0;
again:
    i++;
    if (i < n) goto again;
    if (i > 100) goto out;
    i = i * 2;
out:
    return i;
}

int logic(int a, int b, unsigned u) {
    int x = a && b;
    int y = a || !b;
    int z = (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b);
    x = x << 2;
    u = u >> 1;
    a = a >> 1;
    x |= y;
    x &= ~z;
    x ^= a % 7;
    x -= -b;
    int c = (x++, y--, ++z);
    return x + y + z + c + (int)u;
}

int main(void) {
    return collatz(27) + loops(10) + classify(2) + jumps(5) + logic(3, 4, 9u);
}
