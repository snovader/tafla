// The runtime that the code tafla-gen generates includes: tafla.hpp but
// TableBuilder, which generated code doesn't call, so that a translation unit
// that only writes and reads generated messages compiles in less time and
// memory, into the same code. One that builds tables with TableBuilder too
// includes table_builder.hpp, or tafla.hpp, beside it.

#ifndef TAFLA_GENERATED_HPP
#define TAFLA_GENERATED_HPP

#include "array_view.hpp"
#include "bools.hpp"
#include "bytes.hpp"
#include "element.hpp"
#include "errors.hpp"
#include "float16.hpp"
#include "layout.hpp"
#include "string_vector.hpp"
#include "structs.hpp"
#include "table_reader.hpp"
#include "table_vector.hpp"
#include "table_writer.hpp"
#include "vector.hpp"

#endif
