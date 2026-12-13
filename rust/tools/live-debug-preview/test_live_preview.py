#!/usr/bin/env python3
"""Bounded end-to-end test against the live Rust bridge (no recordings)."""
import base64
import unittest
from server import Bridge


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
            old_b = old_c = False
            for b, c in [(False,False),(True,False),(False,True),(True,True)]:
                step(click=(74,70))
                if b != old_b:
                    step(click=(47,128))
                if c != old_c:
                    step(click=(47,160))
                staged = step(throttle=0)
                self.assertEqual((staged['B'], staged['C']), (old_b,old_c))
                applied = step(throttle=0,click=(332,201))
                generation += 1
                self.assertEqual(applied['generation'], generation)
                self.assertEqual((applied['B'],applied['C']), (b,c))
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
                print(f"B={b} C={c}: started, starter released, RPM={running['rpm']:.1f}, live PCM OK", flush=True)
                old_b,old_c = b,c
        finally:
            bridge.process.terminate()
            bridge.process.wait(timeout=5)
            bridge.process.stdin.close()
            bridge.process.stdout.close()


if __name__ == '__main__':
    unittest.main()
