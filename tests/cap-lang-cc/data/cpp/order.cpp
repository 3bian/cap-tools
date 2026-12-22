extern "C" int puts(const char *s);

class Noisy {
public:
    Noisy(const char *name) : name_(name) {}
    ~Noisy() { puts(name_); }
private:
    const char *name_;
};

int main() {
    Noisy a("a");
    Noisy b("b");
    return 0;
}
