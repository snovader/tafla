"""What importing ``tafla`` loads: ``TableBuilder`` only once it's used, since
the code that tafla-gen generates doesn't use it. Each test of what's loaded
runs in an interpreter of its own, since this one has loaded it already."""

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
    used.append(tafla.TableBuilder)

# With the GIL, lets another thread run while one imports the module
sys.setswitchinterval(1e-6)
threads = [threading.Thread(target=use, args=(i,)) for i in range(THREADS)]
for thread in threads:
    thread.start()
for thread in threads:
    thread.join()

from tafla.table_builder import TableBuilder
print(len(used), all(one is TableBuilder for one in used))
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

    def test_lists_every_public_name_before_table_builder_is_loaded(self) -> None:
        printed = run(
            "import sys, tafla\n"
            "print(set(tafla.__all__) - set(dir(tafla)))\n"
            f"{PRINT_WHETHER_LOADED}"
        )
        self.assertEqual(printed, ["set()", "False"])

    def test_gives_threads_that_first_use_table_builder_at_once_the_same_class(
        self,
    ) -> None:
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
