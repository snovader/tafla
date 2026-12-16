# The tests of the code that tafla-gen generates from the example schemas in
# schemas/, whose golden files lie in a directory of each schema's name here

# The declarations of the example schemas, which the tests' lists of messages
# and structs must name
add_library(tafla_test_schema STATIC schema.cpp)
target_link_libraries(tafla_test_schema PUBLIC tafla_test_common)
target_compile_definitions(tafla_test_schema PRIVATE TAFLA_SCHEMAS="${PROJECT_SOURCE_DIR}/../schemas")

foreach(test generated_all_types_test generated_fixed_fields_test generated_layouts_test generated_presence_test
             generated_shapes_test generated_string_vectors_test shapes_cases_test)
    add_executable(${test} ${test}.cpp)
    target_include_directories(${test} PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
    target_link_libraries(${test} PRIVATE tafla_test_schema GTest::gtest_main)
    gtest_discover_tests(${test} DISCOVERY_TIMEOUT 60 PROPERTIES ENVIRONMENT "RC_PARAMS=max_success=256")
endforeach()
