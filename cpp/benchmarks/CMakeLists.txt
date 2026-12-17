# The comparison of tafla with other C++ libraries that encode tables, which
# README.md describes. It needs FlatBuffers, protobuf and msgpack-cxx, such as
# Homebrew's or a Linux distribution's packages.

find_package(flatbuffers CONFIG REQUIRED)
find_package(Protobuf CONFIG REQUIRED)
find_package(msgpack-cxx CONFIG REQUIRED)

# Reuse the tests' pinned JSON writer for timing reports, including builds
# that omit the tests.
if(NOT TARGET nlohmann_json::nlohmann_json)
    include(FetchContent)
    include(../tests/dependencies.cmake)
    set(JSON_BuildTests OFF CACHE INTERNAL "")
    FetchContent_MakeAvailable(nlohmann_json)
endif()

set(TAFLA_GENERATED ${CMAKE_CURRENT_BINARY_DIR}/generated)
file(MAKE_DIRECTORY ${TAFLA_GENERATED})

# flatc's and protoc's code of the workloads and of the strings suite's
# table, generated at build time, as those libraries' documentation builds it
foreach(schema workloads strings)
    add_custom_command(
        OUTPUT ${TAFLA_GENERATED}/${schema}_generated.h
        COMMAND flatbuffers::flatc --cpp -o ${TAFLA_GENERATED} ${CMAKE_CURRENT_SOURCE_DIR}/schemas/${schema}.fbs
        DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/schemas/${schema}.fbs
        COMMENT "Generating FlatBuffers' code of ${schema}.fbs")
endforeach()
add_custom_target(tafla_benchmarks_flatbuffers DEPENDS ${TAFLA_GENERATED}/workloads_generated.h
                                                       ${TAFLA_GENERATED}/strings_generated.h)

add_library(tafla_benchmarks_protobuf STATIC ${CMAKE_CURRENT_SOURCE_DIR}/schemas/messages.proto
                                             ${CMAKE_CURRENT_SOURCE_DIR}/schemas/strings.proto)
target_link_libraries(tafla_benchmarks_protobuf PUBLIC protobuf::libprotobuf)
target_include_directories(tafla_benchmarks_protobuf PUBLIC ${TAFLA_GENERATED})
protobuf_generate(TARGET tafla_benchmarks_protobuf IMPORT_DIRS ${CMAKE_CURRENT_SOURCE_DIR}/schemas
                  PROTOC_OUT_DIR ${TAFLA_GENERATED})

add_library(tafla_benchmarks_common INTERFACE)
add_dependencies(tafla_benchmarks_common tafla_benchmarks_flatbuffers)
target_include_directories(tafla_benchmarks_common INTERFACE ${CMAKE_CURRENT_SOURCE_DIR}/src
                                                              ${CMAKE_CURRENT_SOURCE_DIR}/generated ${TAFLA_GENERATED})
target_compile_definitions(tafla_benchmarks_common INTERFACE MSGPACK_NO_BOOST)
target_link_libraries(tafla_benchmarks_common INTERFACE tafla::tafla tafla_warnings tafla_benchmarks_protobuf
                                                        flatbuffers::flatbuffers msgpack-cxx)

add_library(tafla_benchmark_report STATIC src/report.cpp)
target_link_libraries(tafla_benchmark_report PUBLIC tafla::tafla PRIVATE tafla_warnings nlohmann_json::nlohmann_json)
target_compile_definitions(tafla_benchmark_report PRIVATE
    TAFLA_COMPILER="${CMAKE_CXX_COMPILER_ID} ${CMAKE_CXX_COMPILER_VERSION}"
    TAFLA_PLATFORM="${CMAKE_SYSTEM_NAME} ${CMAKE_SYSTEM_VERSION}"
    TAFLA_ARCH="${CMAKE_SYSTEM_PROCESSOR}")

foreach(program comparison strings encoding allocation lists builders)
    add_executable(tafla_${program} src/${program}.cpp)
    target_link_libraries(tafla_${program} PRIVATE tafla_benchmarks_common tafla_benchmark_report)
endforeach()

if(TAFLA_BUILD_TESTS)
    add_executable(benchmarks_test tests/benchmarks_test.cpp tests/harness_test.cpp)
    target_link_libraries(benchmarks_test PRIVATE tafla_benchmarks_common tafla_benchmark_report nlohmann_json::nlohmann_json GTest::gtest_main)
    gtest_discover_tests(benchmarks_test DISCOVERY_TIMEOUT 60)
endif()
