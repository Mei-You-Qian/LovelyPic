cmake_minimum_required(VERSION 3.20)
project(lovelypic_wechat_qr LANGUAGES CXX)

# Use the static build tree prepared by scripts/build-wechat.ps1.
find_package(OpenCV 4.13.0 EXACT REQUIRED CONFIG COMPONENTS wechat_qrcode
             PATHS "${OpenCV_DIR}" NO_DEFAULT_PATH)
add_executable(wechat-qr worker.cpp)
target_compile_features(wechat-qr PRIVATE cxx_std_17)
target_link_libraries(wechat-qr PRIVATE opencv_wechat_qrcode)
set_property(TARGET wechat-qr PROPERTY MSVC_RUNTIME_LIBRARY MultiThreaded)
