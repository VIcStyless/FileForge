cmake_minimum_required(VERSION 3.10)
set(PROJECT_NAME "fileforge_native")
project(${PROJECT_NAME} LANGUAGES C)

# Runs cargo for the Rust engine; sets FILEFORGE_ENGINE_LIB.
add_subdirectory("${CMAKE_CURRENT_SOURCE_DIR}/../src" "${CMAKE_CURRENT_BINARY_DIR}/engine")

# Flutter copies these next to the executable (Windows) or into lib/ (Linux).
set(fileforge_native_bundled_libraries "${FILEFORGE_ENGINE_LIB}" PARENT_SCOPE)
