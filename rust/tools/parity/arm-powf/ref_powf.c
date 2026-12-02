/* The reference side of the powf parity gate: the C original, unmodified.
 *
 * Reads "x_bits y_bits" as hex uint32 pairs, one per line, and writes the bits
 * of powf(x, y) back as hex, one per line.
 *
 * Built by run_powf_parity.sh with -ffp-contract=off so that no fused multiply-
 * add is generated: the Rust port does not emit any either, and a contraction
 * on one side only would make the gate lie.
 */
#include <inttypes.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

float powf(float, float);

static uint32_t bits_of(float f)
{
  uint32_t u;
  memcpy(&u, &f, sizeof u);
  return u;
}

static float float_of(uint32_t u)
{
  float f;
  memcpy(&f, &u, sizeof f);
  return f;
}

int main(void)
{
  char line[128];
  while (fgets(line, sizeof line, stdin))
    {
      uint32_t ix, iy;
      if (sscanf(line, "%" SCNx32 " %" SCNx32, &ix, &iy) != 2)
	continue;
      printf("%08" PRIx32 "\n", bits_of(powf(float_of(ix), float_of(iy))));
    }
  return 0;
}
