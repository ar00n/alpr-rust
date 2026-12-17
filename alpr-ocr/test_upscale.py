import unittest

import numpy as np

from upscale import (
    MAX_INPUT_BYTES,
    crop_model_output,
    pad_to_square,
    validate_image_bytes,
)


class UpscaleHelpersTest(unittest.TestCase):
    def test_pad_to_square_preserves_image_and_returns_padding(self):
        image = np.zeros((20, 80, 3), dtype=np.uint8)
        image[:, :, 1] = 127

        padded, (left, top) = pad_to_square(image)

        self.assertEqual(padded.shape, (80, 80, 3))
        self.assertEqual((left, top), (0, 30))
        np.testing.assert_array_equal(padded[30:50, :, :], image)

    def test_validate_image_bytes_rejects_empty_and_oversized_payloads(self):
        with self.assertRaises(ValueError):
            validate_image_bytes(b"")

        with self.assertRaises(ValueError):
            validate_image_bytes(b"x" * (MAX_INPUT_BYTES + 1))

    def test_crop_model_output_uses_padded_image_scale(self):
        output = np.zeros((512, 512, 3), dtype=np.uint8)
        output[:, :, 0] = 255

        cropped = crop_model_output(
            output,
            original_width=276,
            original_height=155,
            padded_width=276,
            padded_height=276,
            left=0,
            top=60,
        )

        self.assertEqual(cropped.shape[:2], (288, 512))
        self.assertEqual(int(cropped[:, :, 0].mean()), 255)


if __name__ == "__main__":
    unittest.main()
