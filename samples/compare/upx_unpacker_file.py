# @file upx_unpacker_file.py
# @brief Unpacks one file with the core of upx-unpacker, the Binary Ninja plugin.
# @details The core does not import Binary Ninja, and this calls the function that
#          its command `Unpack to File...` calls. The last line of the standard
#          error says what it noticed.
#          usage: upx_unpacker_file.py PROGRAM OUTPUT
# @author Santiago Caicedo
# @date 2026-12-28
# @since 1.0.0
# @copyright Apache-2.0
"""Unpacks one file with the core of upx-unpacker."""

import sys

from upx_unpacker.core.unpack import unpack

with open(sys.argv[1], "rb") as packed:
    contents = packed.read()
try:
    result = unpack(contents)
except Exception as error:  # Whatever it is, there is no file.
    sys.exit(f"{type(error).__name__}: {error}")
with open(sys.argv[2], "wb") as unpacked:
    unpacked.write(result.data)
print("; ".join(result.issues), file=sys.stderr)
