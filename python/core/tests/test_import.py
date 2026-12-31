"""What importing ``tafla`` loads. Each test of the first use of a name runs
in an interpreter of its own, since this one has imported the names already."""

import subprocess
import sys
import unittest

import tafla

PRINT_WHETHER_LOADED = 'print("tafla.table_builder" in sys.modules)'

USE_FROM_THREADS = """
import sys
import threading
import tafla

THREADS = 8
barrier = threading.Barrier(THREADS)
used = []

def use(number):
    barrier.wait()
    if number % 2:
        # Which the native writer converts with a module that TableBuilder
        # imports too, and that it imports itself the first time
        tafla.TableWriter(1).set_float32_array(0, range(3))
        helper = tafla.float16_bits
        builder = tafla.TableBuilder
    else:
        builder = tafla.TableBuilder
        helper = tafla.float16_bits
    used.append((builder, helper))

# With the GIL, lets another thread run while one imports the module
sys.setswitchinterval(1e-6)
threads = [threading.Thread(target=use, args=(i,)) for i in range(THREADS)]
for thread in threads:
    thread.start()
for thread in threads:
    thread.join()

from tafla.float16 import float16_bits
from tafla.table_builder import TableBuilder
print(len(used), all(pair == (TableBuilder, float16_bits) for pair in used))
"""

USE_WHILE_IMPORTING = """
import sys
import tafla

def write():
    tafla.TableWriter(1).set_float32_array(0, range(3))

class Finder:
    def find_spec(self, name, path=None, target=None):
        if name == "tafla.elements":
            sys.meta_path.remove(self)
            write()

sys.meta_path.insert(0, Finder())
write()
print("written")
"""


def run(code: str) -> list[str]:
    """Runs ``code`` in an interpreter of its own, which uses the same
    implementation as this one, and returns the lines that it printed. Fails
    after a minute, rather than waiting for threads that wait for each other."""
    result = subprocess.run(
        [sys.executable, "-c", code],
        capture_output=True,
        text=True,
        check=True,
        timeout=60,
    )
    return result.stdout.splitlines()


class TestImport(unittest.TestCase):
    def test_loads_table_builder_when_its_first_used(self) -> None:
        for use in (
            "TableBuilder = tafla.TableBuilder",
            "from tafla import TableBuilder",
            "from tafla import *",
        ):
            with self.subTest(use=use):
                printed = run(
                    "import sys, tafla\n"
                    f"{PRINT_WHETHER_LOADED}\n"
                    f"{use}\n"
                    f"{PRINT_WHETHER_LOADED}\n"
                    "print(TableBuilder)"
                )
                self.assertEqual(
                    printed,
                    ["False", "True", "<class 'tafla.table_builder.TableBuilder'>"],
                )

    def test_float16_bits_can_be_used_without_loading_the_builder(self) -> None:
        printed = run(
            "import sys, tafla\n"
            "print('tafla.float16' in sys.modules)\n"
            "print(hex(tafla.float16_bits(-0.0)))\n"
            f"{PRINT_WHETHER_LOADED}"
        )
        if tafla.IMPLEMENTATION == "native":
            self.assertEqual(printed[0], "False")
        self.assertEqual(printed[1:], ["0x8000", "False"])

    def test_imports_float16_bits_before_or_after_table_builder(self) -> None:
        for use in (
            "from tafla import float16_bits, TableBuilder",
            "from tafla import TableBuilder, float16_bits",
            "from tafla import *",
        ):
            with self.subTest(use=use):
                printed = run(
                    f"{use}\n"
                    "import tafla\n"
                    "print(float16_bits is tafla.float16_bits, hex(float16_bits(1.5)))"
                )
                self.assertEqual(printed, ["True 0x3e00"])

    def test_lists_every_public_name_before_table_builder_is_loaded(self) -> None:
        printed = run(
            "import sys, tafla\n"
            "print(set(tafla.__all__) - set(dir(tafla)))\n"
            f"{PRINT_WHETHER_LOADED}"
        )
        self.assertEqual(printed, ["set()", "False"])

    def test_gives_threads_the_same_builder_and_float16_bits(self) -> None:
        self.assertEqual(run(USE_FROM_THREADS), ["8 True"])

    def test_writes_a_table_while_the_first_write_imports_a_module(self) -> None:
        """As a signal handler or a finalizer may, which Python runs while it
        imports the module that the native writer converts a range with"""
        self.assertEqual(run(USE_WHILE_IMPORTING), ["written"])

    def test_raises_the_same_for_an_unknown_attribute_before_table_builder_is_loaded(
        self,
    ) -> None:
        """This interpreter has loaded it, and the test below runs in it"""
        printed = run(
            "import sys, tafla\n"
            "try:\n"
            "    tafla.unknown\n"
            "except AttributeError as error:\n"
            "    print(error, error.name, error.obj is tafla, sep='|')\n"
            f"{PRINT_WHETHER_LOADED}"
        )
        self.assertEqual(
            printed, ["module 'tafla' has no attribute 'unknown'|unknown|True", "False"]
        )

    def test_raises_for_an_unknown_attribute_as_any_module_does(self) -> None:
        name = "unknown"
        with self.assertRaises(AttributeError) as caught:
            getattr(tafla, name)

        self.assertEqual(
            str(caught.exception), "module 'tafla' has no attribute 'unknown'"
        )
        # Which Python suggests the names of like it from
        self.assertEqual(caught.exception.name, name)
        self.assertIs(caught.exception.obj, tafla)


if __name__ == "__main__":
    unittest.main()
