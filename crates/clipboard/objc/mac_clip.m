#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static const size_t FD_MAX_CLIP_TEXT_BYTES = 8u * 1024u * 1024u;
static const size_t FD_MAX_CLIP_PNG_BYTES = 24u * 1024u * 1024u;

int64_t fd_mac_clipboard_change_count(void) {
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        return (int64_t)[pb changeCount];
    }
}

void fd_mac_clipboard_free(uint8_t *buf) {
    if (buf) {
        free(buf);
    }
}

static int copy_data_out(NSData *data, uint8_t kind, size_t max_len, uint8_t **out_buf, size_t *out_len, uint8_t *out_kind) {
    if (!data) return 0;
    NSUInteger len = [data length];
    if (len == 0 || len > max_len) return 0;
    uint8_t *buf = (uint8_t *)malloc((size_t)len);
    if (!buf) return 0;
    memcpy(buf, [data bytes], (size_t)len);
    *out_buf = buf;
    *out_len = (size_t)len;
    *out_kind = kind;
    return 1;
}

static int try_read_image(NSPasteboard *pb, uint8_t **out_buf, size_t *out_len, uint8_t *out_kind) {
    NSData *pngData = [pb dataForType:NSPasteboardTypePNG];
    if (pngData && [pngData length] > 0) {
        if ([pngData length] <= FD_MAX_CLIP_PNG_BYTES) {
            return copy_data_out(pngData, 2, FD_MAX_CLIP_PNG_BYTES, out_buf, out_len, out_kind);
        }
        return 0;
    }

    NSData *tiffData = [pb dataForType:NSPasteboardTypeTIFF];
    if (tiffData && [tiffData length] > 0) {
        NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:tiffData];
        if (rep) {
            NSData *converted = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            if (converted && [converted length] > 0 && [converted length] <= FD_MAX_CLIP_PNG_BYTES) {
                return copy_data_out(converted, 2, FD_MAX_CLIP_PNG_BYTES, out_buf, out_len, out_kind);
            }
        }
    }
    return 0;
}

static int try_read_text(NSPasteboard *pb, uint8_t **out_buf, size_t *out_len, uint8_t *out_kind) {
    NSString *str = [pb stringForType:NSPasteboardTypeString];
    if (!str || [str length] == 0) return 0;
    NSData *utf8 = [str dataUsingEncoding:NSUTF8StringEncoding];
    if (!utf8 || [utf8 length] == 0 || [utf8 length] > FD_MAX_CLIP_TEXT_BYTES) return 0;
    return copy_data_out(utf8, 1, FD_MAX_CLIP_TEXT_BYTES, out_buf, out_len, out_kind);
}

int fd_mac_clipboard_read_fast(uint8_t **out_buf, size_t *out_len, uint8_t *out_kind) {
    if (!out_buf || !out_len || !out_kind) return 0;
    *out_buf = NULL;
    *out_len = 0;
    *out_kind = 0;

    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        NSArray<NSPasteboardType> *types = [pb types];
        if (!types || [types count] == 0) return 0;

        NSUInteger strIdx = [types indexOfObject:NSPasteboardTypeString];
        NSUInteger pngIdx = [types indexOfObject:NSPasteboardTypePNG];
        NSUInteger tiffIdx = [types indexOfObject:NSPasteboardTypeTIFF];
        NSUInteger imgIdx = NSNotFound;
        if (pngIdx != NSNotFound && tiffIdx != NSNotFound) {
            imgIdx = pngIdx < tiffIdx ? pngIdx : tiffIdx;
        } else if (pngIdx != NSNotFound) {
            imgIdx = pngIdx;
        } else if (tiffIdx != NSNotFound) {
            imgIdx = tiffIdx;
        }

        BOOL imageFirst = (imgIdx != NSNotFound) && (strIdx == NSNotFound || imgIdx < strIdx);
        if (imageFirst) {
            if (try_read_image(pb, out_buf, out_len, out_kind)) return 1;
            if (try_read_text(pb, out_buf, out_len, out_kind)) return 1;
            return 0;
        }

        if (try_read_text(pb, out_buf, out_len, out_kind)) return 1;
        if (try_read_image(pb, out_buf, out_len, out_kind)) return 1;
        return 0;
    }
}

int64_t fd_mac_clipboard_write_fast(const uint8_t *buf, size_t len, uint8_t kind, int *out_ok) {
    if (out_ok) *out_ok = 0;
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        if (!pb) return -1;
        if (!buf || len == 0) {
            return (int64_t)[pb changeCount];
        }

        if (kind == 1) {
            if (len > FD_MAX_CLIP_TEXT_BYTES) {
                return (int64_t)[pb changeCount];
            }
            NSString *str = [[NSString alloc] initWithBytes:buf
                                                     length:(NSUInteger)len
                                                   encoding:NSUTF8StringEncoding];
            if (!str) {
                return (int64_t)[pb changeCount];
            }
            [pb clearContents];
            BOOL ok = [pb setString:str forType:NSPasteboardTypeString];
            if (out_ok) *out_ok = ok ? 1 : 0;
            return (int64_t)[pb changeCount];
        } else if (kind == 2) {
            if (len > FD_MAX_CLIP_PNG_BYTES) {
                return (int64_t)[pb changeCount];
            }
            NSData *pngData = [NSData dataWithBytes:buf length:(NSUInteger)len];
            if (!pngData) {
                return (int64_t)[pb changeCount];
            }
            NSPasteboardItem *item = [[NSPasteboardItem alloc] init];
            BOOL setPng = [item setData:pngData forType:NSPasteboardTypePNG];
            NSImage *img = [[NSImage alloc] initWithData:pngData];
            if (img) {
                NSData *tiffData = [img TIFFRepresentation];
                if (tiffData && [tiffData length] > 0) {
                    [item setData:tiffData forType:NSPasteboardTypeTIFF];
                }
            }
            if (setPng) {
                [pb clearContents];
                BOOL ok = [pb writeObjects:@[item]];
                if (out_ok) *out_ok = ok ? 1 : 0;
            }
            return (int64_t)[pb changeCount];
        }

        return (int64_t)[pb changeCount];
    }
}
