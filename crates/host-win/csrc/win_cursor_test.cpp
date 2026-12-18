#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "win_cursor.h"

static const char *check_dxgi_cursor() {
    CursorState cursor;
    DXGI_OUTDUPL_POINTER_SHAPE_INFO info{};
    info.Type = DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME;
    info.Width = 3;
    info.Height = 4;
    info.Pitch = 1;
    info.HotSpot = {1, 1};
    // Top-left invert, top-middle transparent, top-right black, bottom-right white.
    const uint8_t masks[] = {0xc0, 0xc0, 0x80, 0x20};
    if (!cursor.update_shape_from_dxgi(info, masks, sizeof(masks))) return "valid monochrome shape rejected";
    if (cursor.w != 5 || cursor.h != 4 || cursor.hot_x != 2 || cursor.hot_y != 2 || cursor.inset != 1) {
        return "outline padding did not preserve the hotspot";
    }
    auto rgba_at = [&cursor](int x, int y) { return cursor.rgba.data() + (y * cursor.w + x) * 4; };
    const uint8_t white[] = {255, 255, 255, 255};
    const uint8_t black[] = {0, 0, 0, 255};
    if (std::memcmp(rgba_at(0, 0), white, 4) || std::memcmp(rgba_at(1, 1), black, 4) ||
        std::memcmp(rgba_at(3, 1), black, 4) || std::memcmp(rgba_at(3, 2), white, 4)) {
        return "monochrome AND/XOR colors or edge outline are incorrect";
    }
    const uint64_t hash = cursor.shape_hash;
    if (cursor.update_shape_from_dxgi(info, masks, sizeof(masks) - 1)) return "truncated mask was accepted";
    ++info.Height;
    if (cursor.update_shape_from_dxgi(info, masks, sizeof(masks))) return "odd monochrome height was accepted";
    --info.Height;
    info.HotSpot.x = 3;
    if (cursor.update_shape_from_dxgi(info, masks, sizeof(masks))) return "out-of-bounds hotspot was accepted";
    info.HotSpot.x = 0;
    if (!cursor.update_shape_from_dxgi(info, masks, sizeof(masks)) || hash == cursor.shape_hash) {
        return "hotspot was not part of the local shape hash";
    }

    info = {};
    info.Type = DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR;
    info.Width = info.Height = 1;
    info.Pitch = 8;
    const uint8_t pixels[] = {64, 32, 255, 128, 0, 0, 0, 0};
    const uint8_t straight[] = {255, 32, 64, 128};
    const uint8_t premultiplied[] = {32, 16, 128, 128};
    if (!cursor.update_shape_from_dxgi(info, pixels, sizeof(pixels)) ||
        std::memcmp(cursor.rgba.data(), straight, 4) || std::memcmp(cursor.bgra.data(), premultiplied, 4)) {
        return "color cursor is not straight RGBA on the wire and premultiplied BGRA for composition";
    }
    const uint64_t color_hash = cursor.shape_hash;
    CursorState cached;
    cached.copy_overlay_from(cursor);
    ++cursor.x;
    cached.copy_overlay_from(cursor);
    if (cached.x != cursor.x || cached.shape_hash != color_hash || !cached.rgba.empty() ||
        cached.bgra != cursor.bgra) return "overlay cache did not reuse the shape while moving";
    info.Pitch = 3;
    if (cursor.update_shape_from_dxgi(info, pixels, sizeof(pixels))) return "short color pitch was accepted";
    return nullptr;
}

static const char *check_gdi_cursor() {
    const uint8_t and_mask[] = {0xff, 0xff, 0xff, 0xff};
    const uint8_t xor_mask[] = {0x80, 0, 0, 0};
    HCURSOR handle = CreateCursor(GetModuleHandleW(nullptr), 1, 1, 2, 2, and_mask, xor_mask);
    CursorState cursor;
    const bool read = handle && read_gdi_cursor(handle, cursor);
    if (handle) DestroyCursor(handle);
    if (!read || cursor.w != 4 || cursor.h != 4 || cursor.hot_x != 2 || cursor.hot_y != 2) {
        return "GDI cursor did not preserve its hotspot and monochrome outline";
    }
    cursor.visible = true;
    cursor.x = cursor.y = -1;
    uint8_t frame[] = {1, 2, 3, 255, 4, 5, 6, 255};
    cursor.blend_bgra(frame, 1, 1, 4);
    const uint8_t expected[] = {255, 255, 255, 255, 4, 5, 6, 255};
    return std::memcmp(frame, expected, sizeof(frame)) ? "software cursor clipping modified pixels outside the frame" : nullptr;
}

static const char *check_cursor_delivery() {
    struct Peer {
        uint64_t epoch = 0;
        bool client_ready = false;
        bool accepts = true;
        bool accepts_hidden = true;
        std::vector<uint8_t> sent;
    } peer;
    CursorDelivery delivery;
    delivery.epoch_cb = [](void *ctx, bool *client_ready) {
        const auto &peer = *static_cast<Peer *>(ctx);
        *client_ready = peer.client_ready;
        return peer.epoch;
    };
    delivery.submit = [](void *ctx, const FdWinCursorShape *shape) {
        auto &peer = *static_cast<Peer *>(ctx);
        if (!(shape->id ? peer.accepts : peer.accepts_hidden)) return false;
        peer.sent.push_back(shape->id);
        return true;
    };
    CursorState cursor;
    cursor.visible = true;
    cursor.std_cursor_id = 2;
    if (delivery.update(&peer, cursor) || !delivery.embed_cursor_in_video || !peer.sent.empty()) {
        return "legacy peer did not retain the embedded cursor";
    }
    peer.epoch = 1;
    peer.accepts = false;
    if (delivery.update(&peer, cursor) || !delivery.embed_cursor_in_video) {
        return "cursor embedding turned off before accepting a shape";
    }
    peer.accepts = true;
    if (delivery.update(&peer, cursor) || !delivery.embed_cursor_in_video || peer.sent != std::vector<uint8_t>{2}) {
        return "video embedding turned off before the client decoded a cursor";
    }
    peer.client_ready = true;
    if (!delivery.update(&peer, cursor) || delivery.embed_cursor_in_video || peer.sent.size() != 1) {
        return "client cursor confirmation did not disable video embedding";
    }
    if (delivery.update(&peer, cursor) || peer.sent.size() != 1) return "unchanged cursor was sent again";
    cursor.visible = false;
    peer.accepts_hidden = false;
    if (delivery.update(&peer, cursor) || delivery.embed_cursor_in_video) {
        return "embedding resumed while a previously accepted cursor could still be shown";
    }
    peer.accepts_hidden = true;
    if (!delivery.update(&peer, cursor) || !delivery.embed_cursor_in_video || peer.sent.back() != 0) {
        return "accepted hide did not restore video embedding";
    }
    cursor.visible = true;
    delivery.update(&peer, cursor);
    peer.epoch = 2;
    peer.client_ready = false;
    const size_t before_reconnect = peer.sent.size();
    if (!delivery.update(&peer, cursor) || !delivery.embed_cursor_in_video) return "new peer did not require confirmation";
    if (peer.sent.size() != before_reconnect + 1 || peer.sent.back() != 2) return "new epoch did not resend the latest shape";
    peer.client_ready = true;
    delivery.update(&peer, cursor);
    peer.client_ready = false;
    if (!delivery.update(&peer, cursor) || !delivery.embed_cursor_in_video) return "lost confirmation did not restore embedding";
    peer.epoch = 0;
    if (delivery.update(&peer, cursor) || !delivery.embed_cursor_in_video) return "downgrade changed active video embedding";
    return nullptr;
}

extern "C" const char *fd_host_win_check_cursor_logic() {
    if (const char *error = check_dxgi_cursor()) return error;
    if (const char *error = check_gdi_cursor()) return error;
    return check_cursor_delivery();
}
