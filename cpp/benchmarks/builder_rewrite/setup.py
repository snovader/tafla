#!/usr/bin/env python3
"""Copies the builders that the harness compares into namespaces of their own.

Usage: setup.py <out> [main revision] [#212 revision] [vector revision]

Writes <out>/<namespace>/*.hpp for each builder that isn't this branch's:
tafla_main (main's), tafla_212 (#212's), tafla_vec (this branch's builder
when its buffer was a `std::vector` kept as long as its capacity, which
zeroes the room it grows into), and tafla_rea (this branch's, growing its
buffer with `std::realloc()`, as Rust's `Vec` does, and handing it over as
`Bytes` that free it with `std::free()`). The harness includes this branch's
own headers as `tafla`.
"""

import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
HEADERS = "cpp/include/tafla"

# The runtime's buffer, with its allocation grown by std::realloc()
REALLOC_BUFFER = '''class TableBuffer {
public:
    static constexpr std::size_t kFirstCapacity = 256;
    static constexpr std::size_t kRoomForAField = 64;
    static constexpr std::size_t kMostRoomForFields = 64 << 10;
    static constexpr std::size_t kFourfoldBelow = 64 << 10;

    TableBuffer() noexcept = default;

    explicit TableBuffer(std::span<std::uint8_t> bytes) noexcept
        : data_(bytes.data()), capacity_(bytes.size()), fixed_(true) {}

    TableBuffer(TableBuffer&& other) noexcept
        : data_(std::exchange(other.data_, nullptr)),
          size_(std::exchange(other.size_, 0)),
          capacity_(std::exchange(other.capacity_, 0)),
          fixed_(std::exchange(other.fixed_, false)) {}

    TableBuffer& operator=(TableBuffer&& other) noexcept {
        if (this != &other) {
            release_memory();
            data_ = std::exchange(other.data_, nullptr);
            size_ = std::exchange(other.size_, 0);
            capacity_ = std::exchange(other.capacity_, 0);
            fixed_ = std::exchange(other.fixed_, false);
        }
        return *this;
    }

    TableBuffer(const TableBuffer&) = delete;
    TableBuffer& operator=(const TableBuffer&) = delete;

    ~TableBuffer() {
        release_memory();
    }

    [[nodiscard]] std::uint8_t* data() noexcept {
        return data_;
    }

    [[nodiscard]] const std::uint8_t* data() const noexcept {
        return data_;
    }

    [[nodiscard]] std::size_t size() const noexcept {
        return size_;
    }

    [[nodiscard]] static std::size_t first_capacity(std::size_t header, std::size_t fields) noexcept {
        const auto room = static_cast<std::size_t>(
            (std::min<std::uint64_t>)(saturating_product(fields, kRoomForAField), kMostRoomForFields));
        const auto capacity = header > SIZE_MAX - room ? SIZE_MAX : header + room;
        return (std::max)(kFirstCapacity, capacity);
    }

    void start(std::size_t header, std::size_t capacity) {
        if (fixed_) {
            if (header > capacity_) {
                throw_too_short(header, capacity_);
            }
        } else if (capacity > capacity_) {
            replace(capacity, 0);
        }
        size_ = 0;
    }

    TAFLA_ALWAYS_INLINE std::uint8_t* extend(std::size_t count) {
        if (count > capacity_ - size_) [[unlikely]] {
            grow(count);
        }
        std::uint8_t* at = data_ + size_;
        size_ += count;
        return at;
    }

    TAFLA_ALWAYS_INLINE void reserve_more(std::size_t count) {
        if (count > capacity_ - size_) [[unlikely]] {
            grow(count);
        }
    }

    void reserve_likely(std::size_t count) {
        if (!fixed_) {
            reserve_more(count);
        }
    }

    void truncate(std::size_t size) noexcept {
        size_ = size;
    }

    [[nodiscard]] Bytes release() {
        if (fixed_) {
            auto copy = Bytes::copy_of({data_, size_});
            *this = TableBuffer();
            return copy;
        }
        Bytes released(std::exchange(data_, nullptr), size_);
        *this = TableBuffer();
        return released;
    }

private:
    TAFLA_COLD void grow(std::size_t count) {
        const auto needed = count > SIZE_MAX - size_ ? SIZE_MAX : size_ + count;
        if (fixed_) {
            throw_too_short(needed, capacity_);
        }

        const std::size_t factor = capacity_ < kFourfoldBelow ? 4 : 2;
        const auto grown = capacity_ > SIZE_MAX / factor ? SIZE_MAX : factor * capacity_;
        constexpr std::size_t most = PTRDIFF_MAX;
        if (needed > most) {
            throw std::bad_alloc();
        }
        replace((std::max)({needed, (std::min)(grown, most), kFirstCapacity}), size_);
    }

    /// Grows the allocation with std::realloc(), which keeps the bytes and,
    /// for a large one, can extend it in place or remap its pages, or
    /// allocates anew when nothing is kept
    void replace(std::size_t capacity, std::size_t keep) {
        void* grown = nullptr;
        if (keep != 0 && data_ != nullptr) {
            grown = std::realloc(data_, capacity);
        } else {
            grown = std::malloc(capacity == 0 ? 1 : capacity);
            if (grown != nullptr) {
                std::free(data_);
            }
        }
        if (grown == nullptr) {
            throw std::bad_alloc();
        }
        data_ = static_cast<std::uint8_t*>(grown);
        capacity_ = capacity;
    }

    void release_memory() noexcept {
        if (!fixed_) {
            std::free(data_);
        }
    }

    std::uint8_t* data_ = nullptr;
    std::size_t size_ = 0;
    std::size_t capacity_ = 0;
    bool fixed_ = false;
};
'''

FREE_MEMBER = """    struct Free {
        void operator()(std::uint8_t* data) const noexcept {
            std::free(data);
        }
    };

    std::unique_ptr<std::uint8_t[], Free> data_;"""


def headers_at(revision):
    names = subprocess.run(
        ["git", "-C", str(ROOT), "ls-tree", "--name-only", f"{revision}:{HEADERS}"],
        check=True, capture_output=True, text=True,
    ).stdout.split()
    return {
        name: subprocess.run(
            ["git", "-C", str(ROOT), "show", f"{revision}:{HEADERS}/{name}"],
            check=True, capture_output=True, text=True,
        ).stdout
        for name in names
    }


def working_headers():
    return {path.name: path.read_text() for path in (ROOT / HEADERS).glob("*.hpp")}


def renamed(text, namespace):
    suffix = namespace.upper()
    text = re.sub(r"\bnamespace tafla\b", f"namespace {namespace}", text)
    text = re.sub(r"\btafla::", f"{namespace}::", text)
    text = re.sub(r"\bTAFLA_([A-Z0-9_]*_HPP)\b", rf"{suffix}_\1", text)
    return text


def replaced(text, old, new):
    assert old in text, old[:60]
    return text.replace(old, new, 1)


def realloc(headers):
    builder = headers["table_builder.hpp"]
    start = builder.index("class TableBuffer {")
    end = builder.index("};\n", start) + 3
    builder = builder[:start] + REALLOC_BUFFER + builder[end:]
    builder = replaced(builder, "#include <initializer_list>\n", "#include <cstdlib>\n#include <initializer_list>\n")

    bytes = headers["bytes.hpp"]
    bytes = replaced(bytes, "    std::unique_ptr<std::uint8_t[]> data_;", FREE_MEMBER)
    bytes = replaced(
        bytes,
        "    Bytes(std::unique_ptr<std::uint8_t[]> data, std::size_t size) noexcept : data_(std::move(data)), size_(size) {}",
        "    Bytes(std::uint8_t* data, std::size_t size) noexcept : data_(data), size_(size) {}",
    )
    bytes = replaced(
        bytes,
        "            bytes.data_ = std::make_unique_for_overwrite<std::uint8_t[]>(size);",
        """            auto* data = static_cast<std::uint8_t*>(std::malloc(size));
            if (data == nullptr) {
                throw std::bad_alloc();
            }
            bytes.data_.reset(data);""",
    )
    bytes = replaced(bytes, "#include <memory>\n", "#include <cstdlib>\n#include <memory>\n#include <new>\n")
    return {**headers, "table_builder.hpp": builder, "bytes.hpp": bytes}


def write(out, namespace, headers):
    directory = out / namespace
    directory.mkdir(parents=True, exist_ok=True)
    for name, text in headers.items():
        (directory / name).write_text(renamed(text, namespace))


def main():
    out = pathlib.Path(sys.argv[1]).resolve()
    main_revision = sys.argv[2] if len(sys.argv) > 2 else "630f0016"
    rewrite_revision = sys.argv[3] if len(sys.argv) > 3 else "59d1c2d7"
    vector_revision = sys.argv[4] if len(sys.argv) > 4 else "59b79f77"

    write(out, "tafla_main", headers_at(main_revision))
    write(out, "tafla_212", headers_at(rewrite_revision))
    write(out, "tafla_vec", headers_at(vector_revision))
    write(out, "tafla_rea", realloc(working_headers()))


if __name__ == "__main__":
    main()
