// Local pipe worker. Keep OpenCV and its native image parsers outside the UI.
// One detector serves all grayscale passes of one scan. No image paths or URLs.
#include <opencv2/core/utility.hpp>
#include <opencv2/core/utils/logger.hpp>
#include <opencv2/wechat_qrcode.hpp>
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <fcntl.h>
#include <io.h>

namespace {
constexpr uint32_t kMaxSide = 2048;
constexpr uint32_t kMaxResults = 128;
constexpr uint32_t kMaxBytes = 8192;

void send(const void *data, size_t length) {
    if (std::fwrite(data, 1, length, stdout) != length)
        throw std::runtime_error("QR pipe closed");
}

void decode(cv::wechat_qrcode::WeChatQRCode &detector, const cv::Mat &image, bool fine) {
    // Try a larger detector input for distant codes on a busy page. OpenCV's
    // default area is 400x400. The decoder selects SR itself for small crops.
    detector.setScaleFactor(fine ? std::min(1.f, 960.f / std::max(image.cols, image.rows)) : -1.f);
    std::vector<cv::Mat> points;
    auto codes = detector.detectAndDecode(image, points);
    if (codes.size() != points.size())
        throw std::runtime_error("Unpaired QR result");
    auto count = static_cast<uint32_t>(std::min<size_t>(codes.size(), kMaxResults));
    send(&count, sizeof(count));
    for (uint32_t i = 0; i < count; ++i) {
        const auto &code = codes[i];
        const auto &corners = points[i];
        if (code.size() > kMaxBytes || corners.depth() != CV_32F ||
            corners.total() * corners.channels() != 8 || !corners.isContinuous())
            throw std::runtime_error("Invalid QR result");
        auto length = static_cast<uint32_t>(code.size());
        send(&length, sizeof(length));
        send(corners.ptr<float>(), 8 * sizeof(float));
        // A QR byte segment may contain embedded NULs or non-UTF-8 bytes.
        send(code.data(), length);
    }
    if (std::fflush(stdout) != 0)
        throw std::runtime_error("QR pipe closed");
}
} // namespace

int main() try {
    if (_setmode(_fileno(stdin), _O_BINARY) < 0 || _setmode(_fileno(stdout), _O_BINARY) < 0)
        return 1;
    cv::utils::logging::setLogLevel(cv::utils::logging::LOG_LEVEL_SILENT);
    cv::setNumThreads(2);
    cv::wechat_qrcode::WeChatQRCode detector(
        "detect.prototxt", "detect.caffemodel", "sr.prototxt", "sr.caffemodel");
    // Little endian width, height, fine flag, then width*height grayscale bytes.
    uint32_t header[3];
    while (std::fread(header, sizeof(header), 1, stdin) == 1) {
        const auto [width, height, fine] = header;
        if (width < 21 || height < 21 || width > kMaxSide || height > kMaxSide || fine > 1)
            return 2;
        cv::Mat image(height, width, CV_8UC1);
        if (std::fread(image.data, 1, image.total(), stdin) != image.total())
            return 3;
        decode(detector, image, fine != 0);
    }
    return 0;
} catch (...) {
    // The parent keeps all successful decodes and reports a degraded scan.
    return 4;
}
