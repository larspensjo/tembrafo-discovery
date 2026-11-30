cmake_minimum_required(VERSION 3.24)
project(vulkan_dispatch LANGUAGES CXX)
find_package(Vulkan REQUIRED COMPONENTS glslc)
add_executable(probe probe.cpp)
target_compile_features(probe PRIVATE cxx_std_17)
target_link_libraries(probe PRIVATE Vulkan::Vulkan)
add_custom_command(OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/shader.spv"
    COMMAND Vulkan::glslc "${CMAKE_CURRENT_SOURCE_DIR}/shader.comp" -o "${CMAKE_CURRENT_BINARY_DIR}/shader.spv"
    DEPENDS shader.comp VERBATIM)
add_custom_target(shader DEPENDS "${CMAKE_CURRENT_BINARY_DIR}/shader.spv")
add_dependencies(probe shader)
