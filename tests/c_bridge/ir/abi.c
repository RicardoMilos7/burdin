struct Floats { float data[3]; };
struct Mixed { long long integer; double real; };
struct Big { unsigned char data[64]; };
#pragma pack(push, 1)
struct Packed { unsigned char tag; int value; };
#pragma pack(pop)
union Number { double real; long long integer; };
struct Floats probe_hfa(struct Floats value) { return value; }
struct Mixed probe_mixed(struct Mixed value) { return value; }
struct Big probe_big(struct Big value) { return value; }
struct Packed probe_packed(struct Packed value) { return value; }
union Number probe_union(union Number value) { return value; }
struct Mixed probe_exhaust(long long a, long long b, long long c, long long d, long long e, long long f, struct Mixed value) { return value; }

struct Floats probe_hfa_exhaust(double a, double b, double c, double d, double e, double f, double g, double h, struct Floats value) { return value; }
