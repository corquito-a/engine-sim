#!/usr/bin/env python3
"""Bounded end-to-end test against the live Rust bridge (no recordings)."""
import base64
import struct
import time
import unittest
import zlib
from server import Bridge


def decode_png_crop(png_bytes, x0, y0, x1, y1):
    assert png_bytes.startswith(b'\x89PNG\r\n\x1a\n')
    pos = 8
    width = height = None
    idat = bytearray()
    while pos < len(png_bytes):
        length, kind = struct.unpack('>I4s', png_bytes[pos:pos + 8])
        data = png_bytes[pos + 8:pos + 8 + length]
        pos += 12 + length
        if kind == b'IHDR':
            width, height = struct.unpack('>II', data[:8])
        elif kind == b'IDAT':
            idat.extend(data)
        elif kind == b'IEND':
            break
    raw = zlib.decompress(bytes(idat))
    stride = 1 + width * 4
    rows = []
    for y in range(y0, y1):
        base = y * stride
        assert raw[base] == 0
        rows.append(raw[base + 1 + x0 * 4:base + 1 + x1 * 4])
    return b''.join(rows)


class LivePreviewTests(unittest.TestCase):
    def test_original_mouse_ignition_and_starter_coordinates_still_start_engine(self):
        bridge = Bridge()
        def pointer(x, y, down=False, pressed=False):
            return bridge.step([6,x,y,int(down),int(pressed),0,0,-1])
        try:
            pointer(544,60,pressed=True)  # original ignition switch
            pointer(638,60,down=True,pressed=True)  # original starter switch
            for _ in range(18):
                pointer(638,60,down=True)
            for _ in range(22):
                running=pointer(638,60)
            self.assertTrue(running['ignition'])
            self.assertFalse(running['starter'])
            self.assertGreater(running['rpm'],600)
            print(f"Original mouse controls: idle throttle, starter released, RPM={running['rpm']:.1f}",flush=True)
        finally:
            bridge.process.terminate()
            bridge.process.wait(timeout=5)
            bridge.process.stdin.close()
            bridge.process.stdout.close()

    def test_start_and_restart_all_combinations(self):
        bridge = Bridge()
        def step(mask=0, throttle=0.12, click=None):
            x, y = click if click else (-1, -1)
            return bridge.step([6, x, y, 0, int(click is not None), 0, mask, throttle])
        try:
            state = step(throttle=0)
            self.assertFalse(state['ignition'])
            generation = 0
            old_b = False
            for b in [False, True]:
                step(click=(74,70))
                if b != old_b:
                    step(click=(47,128))
                staged = step(throttle=0)
                self.assertEqual(staged['B'], old_b)
                applied = step(throttle=0,click=(332,201))
                generation += 1
                self.assertEqual(applied['generation'], generation)
                self.assertEqual(applied['B'], b)
                self.assertFalse(applied['ignition'])
                step(throttle=0,click=(74,70))
                step(mask=3)  # ignition edge plus starter held
                for _ in range(18):
                    step(mask=2)
                released_rpm = []
                for _ in range(22):
                    running = step()
                    released_rpm.append(running['rpm'])
                self.assertTrue(running['ignition'])
                self.assertFalse(running['starter'])
                # EJ25 starter target is 500 RPM; require sustained running
                # above it after >2 seconds with the starter released.
                self.assertGreater(min(released_rpm[-5:]), 600)
                self.assertTrue(any(base64.b64decode(running['pcm'])))
                self.assertTrue(base64.b64decode(running['image']).startswith(b'\x89PNG'))
                print(f"B={b}: started, starter released, RPM={running['rpm']:.1f}, live PCM OK", flush=True)
                old_b = b
        finally:
            bridge.process.terminate()
            bridge.process.wait(timeout=5)
            bridge.process.stdin.close()
            bridge.process.stdout.close()

    def test_fps_readouts_update_and_reset_on_restart(self):
        bridge = Bridge()
        def step(x=-1, y=-1, pressed=False, wheel=0):
            return bridge.step([1, x, y, 0, int(pressed), wheel, 0, -1])
        try:
            frame0 = step()
            header_initial = decode_png_crop(
                base64.b64decode(frame0['image']), 1160, 3, 1272, 27
            )
            time.sleep(0.55)
            step()
            frame2 = step()
            header_live = decode_png_crop(
                base64.b64decode(frame2['image']), 1160, 3, 1272, 27
            )
            self.assertNotEqual(header_live, header_initial)

            # Scroll telemetry rail to bottom (Channel::Fps) and SWAP to primary.
            for _ in range(12):
                step(x=1100, y=300, wheel=-8)
            step(x=1226, y=640, pressed=True)

            step(x=74, y=70, pressed=True)  # open Debug
            applied1 = step(x=332, y=201, pressed=True)  # Apply & restart
            self.assertEqual(applied1['generation'], 1)
            fps_reset_1 = decode_png_crop(
                base64.b64decode(applied1['image']), 496, 540, 604, 568
            )

            next1 = step()
            fps_live_1 = decode_png_crop(
                base64.b64decode(next1['image']), 496, 540, 604, 568
            )
            self.assertNotEqual(fps_live_1, fps_reset_1)

            applied2 = step(x=332, y=201, pressed=True)  # Debug stays open across Apply
            self.assertEqual(applied2['generation'], 2)
            fps_reset_2 = decode_png_crop(
                base64.b64decode(applied2['image']), 496, 540, 604, 568
            )
            self.assertEqual(fps_reset_2, fps_reset_1)

            next2 = step()
            fps_live_2 = decode_png_crop(
                base64.b64decode(next2['image']), 496, 540, 604, 568
            )
            self.assertNotEqual(fps_live_2, fps_reset_2)
        finally:
            bridge.process.terminate()
            bridge.process.wait(timeout=5)
            bridge.process.stdin.close()
            bridge.process.stdout.close()


if __name__ == '__main__':
    unittest.main()
