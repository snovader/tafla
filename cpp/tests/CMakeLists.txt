include(FetchContent)

include(dependencies.cmake)

set(gtest_force_shared_crt ON CACHE BOOL "" FORCE)
set(INSTALL_GTEST OFF CACHE BOOL "" FORCE)
set(RC_ENABLE_GTEST ON CACHE BOOL "" FORCE)
set(JSON_BuildTests OFF CACHE INTERNAL "")
FetchContent_MakeAvailable(googletest rapidcheck nlohmann_json)

include(GoogleTest)

# The descriptions of tables that every test builds, writes and reads
add_library(
    tafla_test_common STATIC
    common/build.cpp
    common/cases.cpp
    common/description.cpp
    common/read.cpp
    common/rejections.cpp
    common/strategy.cpp
    common/write.cpp)
target_include_directories(tafla_test_common PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(tafla_test_common PUBLIC tafla::tafla tafla_warnings rapidcheck rapidcheck_gtest GTest::gtest
                                               nlohmann_json::nlohmann_json)
target_compile_definitions(tafla_test_common PUBLIC TAFLA_CONFORMANCE="${PROJECT_SOURCE_DIR}/../conformance")

set(TAFLA_TESTS
    aligned_vectors_test
    array_view_test
    bools_test
    compatibility_test
    conformance_test
    decode_error_test
    exception_safety_test
    float16_test
    format_test
    layout_test
    macros_test
    nested_offset_types_test
    nesting_test
    presence_test
    round_trip_test
    string_vector_test
    table_builder_test
    table_reader_test
    table_writer_test
    utf8_test)

foreach(test ${TAFLA_TESTS})
    add_executable(${test} ${test}.cpp)
    target_link_libraries(${test} PRIVATE tafla_test_common GTest::gtest_main)
    # proptest's 256 cases of each property, rather than RapidCheck's 100
    gtest_discover_tests(${test} DISCOVERY_TIMEOUT 60 PROPERTIES ENVIRONMENT "RC_PARAMS=max_success=256")
endforeach()

add_subdirectory(generated)

# The public headers' contracts of inclusion: tafla/generated.hpp declares
# what generated code calls without TableBuilder, and a translation unit may
# include it and tafla/tafla.hpp in either order, each first in a source of
# its own
add_executable(include_test includes/generated_header_test.cpp includes/generated_then_tafla_test.cpp
                            includes/tafla_then_generated_test.cpp)
target_include_directories(include_test PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/generated)
target_link_libraries(include_test PRIVATE tafla::tafla tafla_warnings GTest::gtest_main)
gtest_discover_tests(include_test DISCOVERY_TIMEOUT 60)

# Each header that tafla-gen generated in the repository, as the first and
# only include of a translation unit, which the build compiles: the tests
# include them after headers of their own, which would hide a header that
# the generated code needs and doesn't include
set(TAFLA_GENERATED_HEADERS
    generated/all_types/all_types.hpp
    generated/fixed_fields/fixed_fields.hpp
    generated/layouts/layouts.hpp
    generated/presence/presence.hpp
    generated/shapes/shapes.hpp
    macros/macros.hpp
    nesting/nesting.hpp
    ../benchmarks/generated/lists/lists.hpp
    ../benchmarks/generated/strings/strings.hpp
    ../benchmarks/generated/tafla/workloads.hpp)
foreach(header ${TAFLA_GENERATED_HEADERS})
    get_filename_component(name ${header} NAME_WE)
    set(source ${CMAKE_CURRENT_BINARY_DIR}/first_include/${name}.cpp)
    file(CONFIGURE OUTPUT ${source} CONTENT "#include \"${CMAKE_CURRENT_SOURCE_DIR}/${header}\"\n")
    list(APPEND TAFLA_FIRST_INCLUDES ${source})
endforeach()
add_library(tafla_first_include OBJECT ${TAFLA_FIRST_INCLUDES})
target_link_libraries(tafla_first_include PRIVATE tafla::tafla tafla_warnings)
