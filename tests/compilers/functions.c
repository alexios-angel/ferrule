int32 add(int32 a, int32 b) { return a + b; }

int32 twice_plus(int32 a) { return 2 * a + 7; }

uint32 mix(uint32 a, uint32 b) { return (a ^ b) * 31 + (a >> 3) - ~b; }

int32 absolute(int32 a) { if (a < 0) return -a; return a; }

int32 maximum(int32 a, int32 b) { return a > b ? a : b; }

int32 clamp(int32 x, int32 low, int32 high) {
  if (x < low) x = low;
  if (x > high) x = high;
  return x;
}

int32 tenth(int32 a) { return a / 10; }

uint32 unsigned_tenth(uint32 a) { return a / 10; }

int32 last_digit(int32 a) { return a % 10; }

int32 quotient(int32 a, int32 b) { return a / b; }

uint64 remainder_of(uint64 a, uint64 b) { return a % b; }

int32 eighth(int32 a) { return a / 8; }

uint32 rotate(uint32 a, uint32 n) { return a << (n & 31) | a >> (-n & 31); }

int32 shift_by(int32 a, int32 n) { return a >> n; }

bool is_power_of_two(uint32 a) { return a != 0 && (a & (a - 1)) == 0; }

int32 narrow(int32 a) { return (int8) a + (uint8) (a >> 8); }

int64 widen(int32 a, uint32 b) { return (int64) a * b; }

int32 sign(int64 a) { return (a > 0) - (a < 0); }

bool between(uint8 c) { return c >= 97 && c <= 122; }

uint8 to_upper(uint8 c) { if (c >= 97 && c <= 122) c -= 32; return c; }

int32 classify(int32 a) {
  if (a == 1) return 10;
  else if (a == 2) return 20;
  else if (a == 3) return -5;
  return 0;
}

int32 load_sum(int32* p) { return p[0] + p[1]; }

void swap(int32* p, int32* q) { int32 t = *p; *p = *q; *q = t; }

void add_to(int32* p, int32 a) { *p += a; }

uint32 read_field(uint8* p) { return *(uint16*) (p + 6); }

void fill(uint8* p, uint8 v) { p[0] = v; p[1] = v; p[2] = v; p[3] = v; }

int32 store_and_load(int32* p, int32* q) { *p = 1; *q = 2; return *p; }

int32 sum_to(uint8 n) { int32 s = 0; for (int32 i = 1; i <= n; i++) s += i * i; return s; }

int32 count_bits(uint16 a) {
  int32 n = 0;
  while (a) { n += a & 1; a >>= 1; }
  return n;
}

uint32 greatest_divisor(uint8 a, uint8 b) {
  uint32 x = a;
  uint32 y = b;
  while (y != 0) { uint32 t = x % y; x = y; y = t; }
  return x;
}

int32 length(uint8* s) { int32 n = 0; while (s[n] != 0) n++; return n; }

int32 sum_array(int32* p, uint8 n) {
  int32 s = 0;
  for (int32 i = 0; i < (n & 7); i++) { if (p[i] == 3) continue; s ^= p[i]; }
  return s;
}

int32 call_once(int32 a) { return ask(a + 1) + 1; }

int32 call_twice(int32 a, int32 b) { int32 x = ask(a); int32 y = ask(b); return x - y; }

void call_if(int32 a, int32* p) { if (a > 5) { *p = a; tell(a, 7); } }

int32 call_last(int32 a) { return ask(a * 3); }

float64 average(float64 a, float64 b) { return (a + b) / (a - b); }

int32 to_int(float64 a) { return (int32) a; }

float64 from_int(int32 a, float64 b) { return a * b; }

float32 single(float32 a, float32 b) { return a * a - b; }

uint32 smaller(uint32 a, uint32 b) { if (b < a) return b; return a; }

uint8 add_saturated(uint8 a, uint8 b) { uint32 s = a + b; if (s > 255) s = 255; return s; }

uint32 swap_bytes(uint32 a) {
  return a << 24 | (a & 65280) << 8 | (a >> 8 & 65280) | a >> 24;
}

void swap_by_xor(uint32* p) { p[0] ^= p[1]; p[1] ^= p[0]; p[0] ^= p[1]; }

uint32 magnitude(int32 a) { uint32 m = a >> 31; return ((uint32) a ^ m) - m; }

uint32 count_ones(uint32 a) {
  a = a - (a >> 1 & 1431655765);
  a = (a & 858993459) + (a >> 2 & 858993459);
  return (a + (a >> 4) & 252645135) * 16843009 >> 24;
}

uint32 pack(uint8 a, uint8 b, uint16 c) { return (uint32) a << 24 | b << 16 | c; }

int32 seventh(int32 a) { return a / 7; }

uint32 weekday(uint32 a) { return a % 7; }

bool is_leap_year(uint16 y) { return y % 4 == 0 && (y % 100 != 0 || y % 400 == 0); }

int32 grade(uint32 n) {
  if (n >= 90) return 4;
  if (n >= 80) return 3;
  if (n >= 70) return 2;
  return 0;
}

float64 larger(float64 a, float64 b) { if (a > b) return a; return b; }

bool same_sign(int32 a, int32 b) { return (a ^ b) >= 0; }

uint64 round_up(uint64 a) { return (a + 15) & ~(uint64) 15; }

void move_point(int32* p, uint8 x) { if (p[2] == 3) { p[0] = x; p[1] = p[0] + 1; } }

uint32 checksum(uint8* p) { return p[0] + p[1] * 3 + p[2] * 5; }

int32 ask_if_positive(int32 a) { int32 r = 0; if (a > 0) r = ask(a); return r; }

uint32 next_power(uint32 a) {
  a--;
  a |= a >> 1;
  a |= a >> 2;
  a |= a >> 4;
  a |= a >> 8;
  a |= a >> 16;
  return a + 1;
}

uint32 half_sum(uint32 a, uint32 b) { return (a & b) + ((a ^ b) >> 1); }

uint32 high_product(uint32 a, uint32 b) { return (uint64) a * b >> 32; }
