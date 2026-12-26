/* Duff's device (task 13.5): the switch's cases are inside the do-while,
   so the function is written flat, as one tagbody. */
void duff(unsigned char *to, unsigned char *from, int count) {
  int n = (count + 7) / 8;
  switch (count % 8) {
  case 0: do { *to++ = *from++;
  case 7:      *to++ = *from++;
  case 6:      *to++ = *from++;
  case 5:      *to++ = *from++;
  case 4:      *to++ = *from++;
  case 3:      *to++ = *from++;
  case 2:      *to++ = *from++;
  case 1:      *to++ = *from++;
          } while (--n > 0);
  }
}

int main(void) {
  unsigned char from[13] = "hello, duff!";
  unsigned char to[13];
  duff(to, from, 13);
  int sum = 0;
  for (int i = 0; i < 13; i++)
    sum += to[i];
  return sum % 256;
}
