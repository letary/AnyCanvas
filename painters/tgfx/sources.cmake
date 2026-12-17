# The tgfx painter is compiled by the INCLUDING build, against the tgfx that build provides (LeCodes
# vendors tgfx with patches; a second copy would be a bug). It needs nothing of the core: the draw
# list comes as words (spec/draw.h), read by its own drawlist.h. Usage from that build's CMakeLists:
#
#   include(${ANYCANVAS_DIR}/painters/tgfx/sources.cmake)
#   target_sources(my-renderer PRIVATE ${ANYCANVAS_TGFX_SOURCES})
#   target_include_directories(my-renderer PRIVATE ${ANYCANVAS_TGFX_INCLUDE_DIRS})
#   target_link_libraries(my-renderer PRIVATE tgfx)
#
# MSVC: every TU that includes tgfx_painter.h needs /Zc:preprocessor (the spec's X-macros).
set(ANYCANVAS_TGFX_DIR ${CMAKE_CURRENT_LIST_DIR})
set(ANYCANVAS_TGFX_SOURCES ${ANYCANVAS_TGFX_DIR}/tgfx_painter.cpp ${ANYCANVAS_TGFX_DIR}/drawlist.cpp)
set(ANYCANVAS_TGFX_INCLUDE_DIRS ${ANYCANVAS_TGFX_DIR})
