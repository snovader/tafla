# Test-only dependencies, pinned, and built from source so that the tests
# build alike on every platform and under the sanitizers. CI caches their
# sources under this file's hash, so the declarations live apart from the
# tests' targets, whose changes don't change what's fetched.
FetchContent_Declare(
    googletest
    GIT_REPOSITORY https://github.com/google/googletest.git
    GIT_TAG 52eb8108c5bdec04579160ae17225d66034bd723 # v1.17.0
    GIT_SHALLOW FALSE
    EXCLUDE_FROM_ALL SYSTEM)
FetchContent_Declare(
    rapidcheck
    GIT_REPOSITORY https://github.com/emil-e/rapidcheck.git
    GIT_TAG 2c3c4365aca21ef4e612768fdc95b1ce8b39a651
    EXCLUDE_FROM_ALL SYSTEM)
FetchContent_Declare(
    nlohmann_json
    URL https://github.com/nlohmann/json/releases/download/v3.12.0/json.tar.xz
    URL_HASH SHA256=42f6e95cad6ec532fd372391373363b62a14af6d771056dbfc86160e6dfff7aa
    EXCLUDE_FROM_ALL SYSTEM)
