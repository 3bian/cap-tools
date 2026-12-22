extern "C" int puts(const char *s);

class Shape {
public:
    virtual ~Shape() {}
    virtual int sides() const { return 0; }
    virtual const char *name() const = 0;
};

class Square : public Shape {
public:
    int sides() const override { return 4; }
    const char *name() const override { return "square"; }
};

int count(const Shape &s) {
    return s.sides();
}

int main() {
    Shape *p = new Square;
    puts(p->name());
    int n = count(*p);
    delete p;
    return n == 4 ? 0 : 1;
}
