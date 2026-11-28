// The maths gate's other side: the same arguments, through the C library's
// entry points, which the linker resolves to `libengine_sim_maths.a`.
//
// If this program were quietly linked against glibc instead, the diff would fail
// on the first argument where the two disagree -- and `engine_sim_maths_abi`
// would not resolve at all, which is the cheaper way to notice.
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>

extern "C" uint32_t engine_sim_maths_abi();

static void line(const char *name, double x, double y) {
    uint64_t bx, by;
    std::memcpy(&bx, &x, 8);
    std::memcpy(&by, &y, 8);
    std::printf("%s,%016llx,%016llx\n", name, (unsigned long long)bx, (unsigned long long)by);
}

static void line2(const char *name, double x, double e, double y) {
    uint64_t bx, be, by;
    std::memcpy(&bx, &x, 8);
    std::memcpy(&be, &e, 8);
    std::memcpy(&by, &y, 8);
    std::printf("%s,%016llx,%016llx,%016llx\n", name, (unsigned long long)bx,
        (unsigned long long)be, (unsigned long long)by);
}

static void line32(const char *name, float x, float y) {
    uint32_t bx, by;
    std::memcpy(&bx, &x, 4);
    std::memcpy(&by, &y, 4);
    std::printf("%s,%08x,%08x\n", name, (unsigned)bx, (unsigned)by);
}

static void line32_2(const char *name, float x, float e, float y) {
    uint32_t bx, be, by;
    std::memcpy(&bx, &x, 4);
    std::memcpy(&be, &e, 4);
    std::memcpy(&by, &y, 4);
    std::printf("%s,%08x,%08x,%08x\n", name, (unsigned)bx, (unsigned)be, (unsigned)by);
}

struct SplitMix64 {
    uint64_t state;
    uint64_t next() {
        state += 0x9e3779b97f4a7c15ull;
        uint64_t z = state;
        z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ull;
        z = (z ^ (z >> 27)) * 0x94d049bb133111ebull;
        return z ^ (z >> 31);
    }
    double unit() { return double(next() >> 11) * (1.0 / 9007199254740992.0); }
};

int main() {
    std::printf("abi,%u\n", engine_sim_maths_abi());

    SplitMix64 rng{0x2545f4914f6cdd1dull};

    for (int i = 0; i < 200000; ++i) {
        double x = rng.unit() * 20000.0 - 10000.0;
        line("sin", x, std::sin(x));
        line("cos", x, std::cos(x));
        line("tan", x, std::tan(x));
    }

    for (int i = 0; i < 50000; ++i) {
        double x = rng.unit() * 2.0 - 1.0;
        line("acos", x, std::acos(x));
    }

    for (int i = 0; i < 50000; ++i) {
        double x = rng.unit() * 1400.0 - 700.0;
        line("exp", x, std::exp(x));
    }

    for (int i = 0; i < 50000; ++i) {
        double x = rng.unit() * 60.0 - 30.0;
        line("tanh", x, std::tanh(x));
    }

    for (int i = 0; i < 100000; ++i) {
        double x = rng.unit() * 200000.0;
        double y = rng.unit() * 8.0 - 4.0;
        line2("pow", x, y, std::pow(x, y));
    }

    // The original computes some filters in `float`; same arguments, one word.
    SplitMix64 rng32{0x123456789abcdef0ull};

    for (int i = 0; i < 100000; ++i) {
        float x = float(rng32.unit() * 20000.0 - 10000.0);
        line32("sinf", x, std::sin(x));
        line32("cosf", x, std::cos(x));
        line32("tanf", x, std::tan(x));
    }

    for (int i = 0; i < 50000; ++i) {
        float x = float(rng32.unit() * 2.0 - 1.0);
        line32("acosf", x, std::acos(x));
    }

    for (int i = 0; i < 50000; ++i) {
        float x = float(rng32.unit() * 1400.0 - 700.0);
        line32("expf", x, std::exp(x));
    }

    for (int i = 0; i < 50000; ++i) {
        float x = float(rng32.unit() * 60.0 - 30.0);
        line32("tanhf", x, std::tanh(x));
    }

    for (int i = 0; i < 100000; ++i) {
        float x = float(rng32.unit() * 200000.0);
        float y = float(rng32.unit() * 8.0 - 4.0);
        line32_2("powf", x, y, std::pow(x, y));
    }

    return 0;
}
