# Builds the Rust engine (../../engine) with cargo and exposes the resulting
# shared library as FILEFORGE_ENGINE_LIB. Set the environment variable
# FILEFORGE_ENGINE_PREBUILT to a built library to skip cargo (CI cross builds).
cmake_minimum_required(VERSION 3.10)
project(fileforge_engine_rust LANGUAGES C)

get_filename_component(_SRC_REAL "${CMAKE_CURRENT_SOURCE_DIR}" REALPATH)
get_filename_component(ENGINE_DIR "${_SRC_REAL}/../../engine" ABSOLUTE)
if(WIN32)
  set(ENGINE_LIB_NAME "fileforge_engine.dll")
else()
  set(ENGINE_LIB_NAME "libfileforge_engine.so")
endif()

if(DEFINED ENV{FILEFORGE_ENGINE_PREBUILT})
  set(FILEFORGE_ENGINE_LIB "$ENV{FILEFORGE_ENGINE_PREBUILT}" PARENT_SCOPE)
  return()
endif()

find_program(CARGO cargo HINTS "$ENV{HOME}/.cargo/bin" "$ENV{USERPROFILE}/.cargo/bin" REQUIRED)
set(CARGO_TARGET_DIR "${ENGINE_DIR}/target/flutter-${CMAKE_SYSTEM_NAME}")
set(ENGINE_OUT "${CARGO_TARGET_DIR}/release/${ENGINE_LIB_NAME}")
file(GLOB_RECURSE ENGINE_SOURCES CONFIGURE_DEPENDS "${ENGINE_DIR}/src/*.rs")

add_custom_command(
  OUTPUT "${ENGINE_OUT}"
  COMMAND "${CARGO}" build --release --lib --manifest-path "${ENGINE_DIR}/Cargo.toml" --target-dir "${CARGO_TARGET_DIR}"
  DEPENDS ${ENGINE_SOURCES} "${ENGINE_DIR}/Cargo.toml" "${ENGINE_DIR}/Cargo.lock"
  COMMENT "Compilando el motor Rust de FileForge"
  USES_TERMINAL
  VERBATIM
)
add_custom_target(fileforge_engine_build ALL DEPENDS "${ENGINE_OUT}")
set(FILEFORGE_ENGINE_LIB "${ENGINE_OUT}" PARENT_SCOPE)
