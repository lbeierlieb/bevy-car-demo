"""The tractor (`tractor.py`) carrying a cultivator, raised: the field tractors'
(`traffic::fields`), which keep it on when they leave the field.

    tools/models/build.sh tractor_cultivator [--render DIR [--views ...]]
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tractor  # noqa: E402

if __name__ == "__main__":
    tractor.main(implement=True)
