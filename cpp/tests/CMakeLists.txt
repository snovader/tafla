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
