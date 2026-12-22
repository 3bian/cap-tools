extern "C" int puts(const char *s);

struct Part {
    Part(const char *n) : name(n) {}
    ~Part() { puts(name); }
    const char *name;
};

struct Base {
    Base(int v) : value(v) {}
    ~Base() { puts("base"); }
    int value;
};

struct Whole : public Base {
    Whole() : second("second"), Base(1), first("first") {}
    ~Whole() { puts("whole"); }
    int get() const { return value + twice(1); }
    int twice(int x) const { return 2 * x; }
    Part first;
    Part second;
};

void bump(Whole &w) {
    w.value = w.value + 1;
}

int main() {
    Whole w;
    bump(w);
    {
        Part inner("inner");
    }
    return w.get() - 4;
}
