template <typename T>
T max(T a, T b) {
    return a > b ? a : b;
}

int main() {
    int i = max<int>(1, 2);
    long l = max<long>(3L, 4L);
    int j = max<int>(i, 5);
    return (int)(l - i - j);
}
