/* Round trip (task 13.6): records, unions, enumerations, arrays,
   globals, strings, static locals and casts. */
struct point { int x; int y; };
struct node { struct node *next; long value; unsigned char tag[4]; };
union word { unsigned int u; float f; };
enum color { RED, GREEN = 2, BLUE };
static int counter = 3;
int table[4] = { 1, 2, 3, 4 };
struct point origin = { 1, 2 };
const char *greeting = "hi \"there\"\n";
double scale = 2.5;
float half = 0.5f;
unsigned long long big = 18446744073709551615ull;
long negative = -9223372036854775807L - 1;
int minimum = -2147483647 - 1;

int next_id(void) {
    static int id = 10;
    id = id + 1;
    return id;
}

long walk(struct node *n) {
    long total = 0;
    while (n != 0) {
        total += n->value + n->tag[1];
        n = n->next;
    }
    return total;
}

unsigned int bits(union word w, int shift) {
    unsigned int u = w.u;
    return (u >> shift) & 0xffu;
}

double mix(int a, float b, double c, unsigned short d) {
    float e = (float)c;
    return a * b + c / e - (double)d + (long)c;
}

int pick(enum color c) {
    struct point p = origin;
    struct point *q = &p;
    q->x += GREEN;
    return c == BLUE ? q->x : table[c] + sizeof(struct node) + _Alignof(long);
}

int main(void) {
    struct node a = { 0, 5, { 1, 2, 3, 4 } };
    struct node b = { &a, 7, { 0 } };
    union word w;
    w.f = half;
    return (int)walk(&b) + next_id() + (int)bits(w, 8) + pick(RED) + greeting[0] + (int)mix(1, 2.0f, scale, 4) + counter;
}
