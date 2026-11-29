/* The reference side of the pow parity gate: the C original, unmodified.
 *
 * Reads "x_bits y_bits" as hex uint64 pairs, one per line, and writes the bits
 * of pow(x, y) back as hex, one per line.
 *
 * Built by run_pow_parity.sh with -ffp-contract=off so that no fused multiply-
 * add is generated: the Rust port does not emit any either, and a contraction
 * on one side only would make the gate lie.
 */
#include <inttypes.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

double pow(double, double);

static uint64_t bits_of(double d)
{
  uint64_t u;
  memcpy(&u, &d, sizeof u);
  return u;
}

static double double_of(uint64_t u)
{
  double d;
  memcpy(&d, &u, sizeof d);
  return d;
}

int main(void)
{
  char line[128];
  while (fgets(line, sizeof line, stdin)) {
    uint64_t ix, iy;
    if (sscanf(line, "%" SCNx64 " %" SCNx64, &ix, &iy) != 2)
      continue;
    printf("%016" PRIx64 "\n", bits_of(pow(double_of(ix), double_of(iy))));
  }
  return 0;
}
