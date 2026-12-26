struct Box {
    int value;
};

int use(std::unique_ptr<Box> b) {
    return b->value;
}

int main() {
    std::unique_ptr<Box> p = std::make_unique<Box>();
    p->value = 7;
    int r = use(std::move(p));
    return p->value + r;
}
