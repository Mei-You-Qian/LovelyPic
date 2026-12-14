# Build-time only. Rust embeds the standalone worker, models and notices.
cmake_minimum_required(VERSION 3.20)
set(version 4.13.0)
set(opencv "${CACHE_DIR}/opencv-${version}")
set(contrib "${CACHE_DIR}/opencv_contrib-${version}")
set(build "${CACHE_DIR}/build")
set(models "${build}/downloads/wechat_qrcode")
set(runtime "${CACHE_DIR}/runtime")
file(MAKE_DIRECTORY "${runtime}")
# Cargo may start separate debug and release builds in the same target tree.
file(LOCK "${CACHE_DIR}/build.lock" TIMEOUT 1800)
set(signature "opencv-${version}")
foreach(name build.cmake CMakeLists.txt worker.cpp)
    file(SHA256 "${CMAKE_CURRENT_LIST_DIR}/${name}" hash)
    string(APPEND signature "-${hash}")
endforeach()
if(EXISTS "${runtime}/ready")
    file(READ "${runtime}/ready" previous)
    if(previous STREQUAL signature AND EXISTS "${runtime}/wechat-qr.exe")
        return()
    endif()
endif()

function(fetch url dest sha)
    file(DOWNLOAD "${url}" "${dest}" EXPECTED_HASH "SHA256=${sha}"
         TLS_VERIFY ON TIMEOUT 600 INACTIVITY_TIMEOUT 90)
endfunction()

function(source name sha)
    set(archive "${CACHE_DIR}/${name}-${version}.tar.gz")
    fetch("https://codeload.github.com/opencv/${name}/tar.gz/refs/tags/${version}" "${archive}" "${sha}")
    if(NOT EXISTS "${CACHE_DIR}/${name}-${version}/.extracted")
        if(name STREQUAL "opencv_contrib")
            file(ARCHIVE_EXTRACT INPUT "${archive}" DESTINATION "${CACHE_DIR}"
                 PATTERNS "opencv_contrib-${version}/modules/wechat_qrcode/*")
        else()
            file(ARCHIVE_EXTRACT INPUT "${archive}" DESTINATION "${CACHE_DIR}")
        endif()
        file(TOUCH "${CACHE_DIR}/${name}-${version}/.extracted")
    endif()
endfunction()

source(opencv 1d40ca017ea51c533cf9fd5cbde5b5fe7ae248291ddf2af99d4c17cf8e13017d)
source(opencv_contrib 1e0077a4fd2960a7d2f4c9e49d6ba7bb891cac2d1be36d7e8e47aa97a9d1039b)
file(MAKE_DIRECTORY "${models}")
function(model name sha)
    set(commit a8b69ccc738421293254aec5ddb38bd523503252)
    fetch("https://raw.githubusercontent.com/WeChatCV/opencv_3rdparty/${commit}/${name}"
          "${models}/${name}" "${sha}")
endfunction()
model(detect.prototxt e8acfc395caf443a47f15686a9b9207b36cb8f7e6ceb8fbaf6466665e68a9466)
model(detect.caffemodel cc49b8c9babaf45f3037610fe499df38c8819ebda29e90ca9f2e33270f6ef809)
model(sr.prototxt 8ae41acba97e8b4a8e741ee350481e49b8e01d787193f470a4c95ee1c02d5b61)
model(sr.caffemodel e5d36889d8e6ef2f1c1f515f807cec03979320ac81792cd8fb927c31fd658ae3)

# Neither video nor image codecs are needed. Only bounded grayscale pixels
# arrive from the Rust decoder, even for malformed source files.
set(offline_flags "")
foreach(component ITT IPP OPENCL MSMF FFMPEG DIRECTX EIGEN LAPACK QUIRC FLATBUFFERS ADE
                  PNG JPEG TIFF WEBP OPENJPEG OPENEXR AVIF JASPER SPNG)
    list(APPEND offline_flags "-DWITH_${component}=OFF")
endforeach()
function(run)
    execute_process(COMMAND "${CMAKE_COMMAND}" ${ARGV} COMMAND_ERROR_IS_FATAL ANY)
endfunction()
run(-S "${opencv}" -B "${build}" -G Ninja -DCMAKE_BUILD_TYPE=Release
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DBUILD_SHARED_LIBS=OFF -DBUILD_WITH_STATIC_CRT=ON
    -DBUILD_LIST=wechat_qrcode "-DOPENCV_EXTRA_MODULES_PATH=${contrib}/modules"
    -DBUILD_TESTS=OFF -DBUILD_PERF_TESTS=OFF -DBUILD_EXAMPLES=OFF -DBUILD_opencv_apps=OFF
    -DBUILD_JAVA=OFF -DBUILD_opencv_python3=OFF -DBUILD_opencv_python2=OFF
    -DCPU_BASELINE=SSE2 -DCPU_DISPATCH=AVX2 -DBUILD_PROTOBUF=ON -DBUILD_ZLIB=ON
    -DENABLE_PCH=OFF -DOPENCV_DNN_OPENCL=OFF ${offline_flags})
run(--build "${build}" --target opencv_wechat_qrcode --parallel "${JOBS}")
run(-S "${CMAKE_CURRENT_LIST_DIR}" -B "${CACHE_DIR}/worker" -G Ninja
    -DCMAKE_BUILD_TYPE=Release "-DOpenCV_DIR=${build}")
run(--build "${CACHE_DIR}/worker")
file(COPY "${CACHE_DIR}/worker/wechat-qr.exe" "${models}/detect.prototxt"
     "${models}/detect.caffemodel" "${models}/sr.prototxt" "${models}/sr.caffemodel"
     DESTINATION "${runtime}")

file(WRITE "${runtime}/NOTICE.txt" "LovelyPic QR worker · OpenCV ${version}\n")
foreach(component "${opencv}" "${contrib}/modules/wechat_qrcode"
                  "${opencv}/3rdparty/protobuf" "${opencv}/3rdparty/zlib")
    get_filename_component(name "${component}" NAME)
    file(READ "${component}/LICENSE" license)
    file(APPEND "${runtime}/NOTICE.txt" "\n--- ${name} ---\n${license}\n")
endforeach()
file(WRITE "${runtime}/ready" "${signature}")
