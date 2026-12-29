#import <AudioToolbox/AudioToolbox.h>
#import <CoreAudio/CoreAudio.h>
#import <Foundation/Foundation.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define FD_MIC_RING_CAP 65536u
#define FD_MIC_RING_MASK (FD_MIC_RING_CAP - 1u)

static pthread_mutex_t gMicCtrlLock = PTHREAD_MUTEX_INITIALIZER;
static AudioUnit gMicUnit = NULL;
static AudioDeviceID gVirtualDev = kAudioObjectUnknown;
static AudioDeviceID gPrevDefaultInput = kAudioObjectUnknown;
static bool gSwitchedDefaultInput = false;
static double gDeviceRate = 48000.0;
static UInt32 gDeviceChannels = 2;
static bool gDeviceInterleaved = false;
static char gActiveDeviceName[256] = {0};

static float gRing[FD_MIC_RING_CAP];
static atomic_uint_fast32_t gRingRead = 0;
static atomic_uint_fast32_t gRingWrite = 0;
static atomic_bool gMicRunning = false;

static float gLastSample = 0.0f;
static float gResamplePrev = 0.0f;
static double gResampleFrac = 0.0;
static uint32_t gResampleInRate = 0;

static UInt32 fd_device_channel_count(AudioDeviceID dev, AudioObjectPropertyScope scope) {
    AudioObjectPropertyAddress addr = {
        kAudioDevicePropertyStreamConfiguration,
        scope,
        kAudioObjectPropertyElementMain
    };
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(dev, &addr, 0, NULL, &size) != noErr || size == 0) {
        return 0;
    }
    AudioBufferList *list = (AudioBufferList *)malloc(size);
    if (!list) return 0;
    UInt32 channels = 0;
    if (AudioObjectGetPropertyData(dev, &addr, 0, NULL, &size, list) == noErr) {
        for (UInt32 i = 0; i < list->mNumberBuffers; i++) {
            channels += list->mBuffers[i].mNumberChannels;
        }
    }
    free(list);
    return channels;
}

static bool fd_device_name(AudioDeviceID dev, char *out, size_t cap) {
    AudioObjectPropertyAddress addr = {
        kAudioDevicePropertyDeviceNameCFString,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    CFStringRef name = NULL;
    UInt32 size = sizeof(name);
    if (AudioObjectGetPropertyData(dev, &addr, 0, NULL, &size, &name) != noErr || !name) {
        return false;
    }
    Boolean ok = CFStringGetCString(name, out, (CFIndex)cap, kCFStringEncodingUTF8);
    CFRelease(name);
    return ok ? true : false;
}

static bool fd_device_uid(AudioDeviceID dev, char *out, size_t cap) {
    AudioObjectPropertyAddress addr = {
        kAudioDevicePropertyDeviceUID,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    CFStringRef uid = NULL;
    UInt32 size = sizeof(uid);
    if (AudioObjectGetPropertyData(dev, &addr, 0, NULL, &size, &uid) != noErr || !uid) {
        return false;
    }
    Boolean ok = CFStringGetCString(uid, out, (CFIndex)cap, kCFStringEncodingUTF8);
    CFRelease(uid);
    return ok ? true : false;
}

static AudioDeviceID fd_find_input_device_by_uid(const char *wantedUid) {
    if (!wantedUid || !wantedUid[0]) return kAudioObjectUnknown;
    AudioObjectPropertyAddress addr = {
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &addr, 0, NULL, &size) != noErr || size == 0) {
        return kAudioObjectUnknown;
    }
    UInt32 count = size / sizeof(AudioDeviceID);
    AudioDeviceID *devs = (AudioDeviceID *)malloc(size);
    if (!devs) return kAudioObjectUnknown;
    AudioDeviceID found = kAudioObjectUnknown;
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, devs) == noErr) {
        for (UInt32 i = 0; i < count; i++) {
            char uid[256] = {0};
            if (fd_device_uid(devs[i], uid, sizeof(uid)) && strcmp(uid, wantedUid) == 0) {
                if (fd_device_channel_count(devs[i], kAudioDevicePropertyScopeInput) > 0) {
                    found = devs[i];
                    break;
                }
            }
        }
    }
    free(devs);
    return found;
}

static bool fd_mic_state_path(char *out, size_t cap) {
    const char *home = getenv("HOME");
    if (!home || !home[0]) return false;
    int n = snprintf(out, cap, "%s/Library/Application Support/FastDesk/mic-takeover.state", home);
    return n > 0 && (size_t)n < cap;
}

static void fd_save_mic_takeover_state(const char *prevUid, const char *virtualUid) {
    char path[1024];
    if (!fd_mic_state_path(path, sizeof(path))) return;
    FILE *fp = fopen(path, "w");
    if (!fp) return;
    fprintf(fp, "prev=%s\nvirtual=%s\n", prevUid ? prevUid : "", virtualUid ? virtualUid : "");
    fclose(fp);
    chmod(path, 0600);
}

static void fd_clear_mic_takeover_state(void) {
    char path[1024];
    if (!fd_mic_state_path(path, sizeof(path))) return;
    unlink(path);
}

static void fd_mic_atexit_restore(void);
static bool gMicAtexitRegistered = false;

static int fd_virtual_mic_priority(const char *name) {
    if (!name || !name[0]) return 999;
    NSString *s = [NSString stringWithUTF8String:name];
    if (!s) return 999;
    if ([s localizedCaseInsensitiveContainsString:@"FastDesk Microphone"]) return 0;
    if ([s localizedCaseInsensitiveContainsString:@"BlackHole"]) return 1;
    if ([s localizedCaseInsensitiveContainsString:@"VB-Cable"]) return 2;
    if ([s localizedCaseInsensitiveContainsString:@"Steam Streaming Microphone"]) return 3;
    return 999;
}

static AudioDeviceID fd_find_virtual_mic(char *outName, size_t outCap) {
    AudioObjectPropertyAddress addr = {
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &addr, 0, NULL, &size) != noErr || size == 0) {
        return kAudioObjectUnknown;
    }
    UInt32 count = size / sizeof(AudioDeviceID);
    AudioDeviceID *devs = (AudioDeviceID *)malloc(size);
    if (!devs) return kAudioObjectUnknown;

    AudioDeviceID best = kAudioObjectUnknown;
    int bestPrio = 999;
    char bestName[256] = {0};

    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, devs) == noErr) {
        for (UInt32 i = 0; i < count; i++) {
            char name[256] = {0};
            if (!fd_device_name(devs[i], name, sizeof(name))) continue;
            int prio = fd_virtual_mic_priority(name);
            if (prio >= bestPrio) continue;
            if (fd_device_channel_count(devs[i], kAudioDevicePropertyScopeOutput) == 0) continue;
            if (fd_device_channel_count(devs[i], kAudioDevicePropertyScopeInput) == 0) continue;
            bestPrio = prio;
            best = devs[i];
            strlcpy(bestName, name, sizeof(bestName));
        }
    }
    free(devs);
    if (best != kAudioObjectUnknown && outName && outCap > 0) {
        strlcpy(outName, bestName, outCap);
    }
    return best;
}

static AudioDeviceID fd_get_default_input_device(void) {
    AudioObjectPropertyAddress addr = {
        kAudioHardwarePropertyDefaultInputDevice,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    AudioDeviceID dev = kAudioObjectUnknown;
    UInt32 size = sizeof(dev);
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, &dev) != noErr) {
        return kAudioObjectUnknown;
    }
    return dev;
}

static bool fd_set_default_input_device(AudioDeviceID dev) {
    AudioObjectPropertyAddress addr = {
        kAudioHardwarePropertyDefaultInputDevice,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    UInt32 size = sizeof(dev);
    return AudioObjectSetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, size, &dev) == noErr;
}

static OSStatus fd_mic_render_cb(
    void *inRefCon,
    AudioUnitRenderActionFlags *ioActionFlags,
    const AudioTimeStamp *inTimeStamp,
    UInt32 inBusNumber,
    UInt32 inNumberFrames,
    AudioBufferList *ioData
) {
    (void)inRefCon;
    (void)ioActionFlags;
    (void)inTimeStamp;
    (void)inBusNumber;

    if (!ioData || ioData->mNumberBuffers == 0) return noErr;

    uint32_t r = atomic_load_explicit(&gRingRead, memory_order_relaxed);
    uint32_t w = atomic_load_explicit(&gRingWrite, memory_order_acquire);
    uint32_t avail = w - r;

    // Keep speech latency tight: if packets arrived in a burst (>140 ms queued), trim to ~40 ms.
    uint32_t maxLag = (uint32_t)(gDeviceRate * 0.14);
    uint32_t targetLag = (uint32_t)(gDeviceRate * 0.04);
    if (avail > maxLag && targetLag < maxLag) {
        r = w - targetLag;
        avail = targetLag;
    }

    float last = gLastSample;

    if (gDeviceInterleaved && ioData->mNumberBuffers == 1) {
        float *dst = (float *)ioData->mBuffers[0].mData;
        UInt32 ch = ioData->mBuffers[0].mNumberChannels;
        if (!dst || ch == 0) return noErr;
        for (UInt32 f = 0; f < inNumberFrames; f++) {
            float s = 0.0f;
            if (avail > 0) {
                s = gRing[r & FD_MIC_RING_MASK];
                r++;
                avail--;
                last = s;
            } else if (fabsf(last) > 1e-5f) {
                last *= 0.92f;
                s = last;
            } else {
                last = 0.0f;
            }
            for (UInt32 c = 0; c < ch; c++) {
                dst[f * ch + c] = s;
            }
        }
    } else {
        for (UInt32 f = 0; f < inNumberFrames; f++) {
            float s = 0.0f;
            if (avail > 0) {
                s = gRing[r & FD_MIC_RING_MASK];
                r++;
                avail--;
                last = s;
            } else if (fabsf(last) > 1e-5f) {
                last *= 0.92f;
                s = last;
            } else {
                last = 0.0f;
            }
            for (UInt32 b = 0; b < ioData->mNumberBuffers; b++) {
                float *dst = (float *)ioData->mBuffers[b].mData;
                if (dst) dst[f] = s;
            }
        }
    }

    gLastSample = last;
    atomic_store_explicit(&gRingRead, r, memory_order_release);
    return noErr;
}

bool fd_host_mac_mic_available(void) {
    char name[256] = {0};
    return fd_find_virtual_mic(name, sizeof(name)) != kAudioObjectUnknown;
}

int fd_host_mac_mic_start(char *out_name, size_t out_name_cap, char *out_err, size_t out_err_cap) {
    pthread_mutex_lock(&gMicCtrlLock);
    if (gMicUnit != NULL && atomic_load(&gMicRunning)) {
        if (out_name && out_name_cap > 0) {
            strlcpy(out_name, gActiveDeviceName, out_name_cap);
        }
        pthread_mutex_unlock(&gMicCtrlLock);
        return 1;
    }

    char devName[256] = {0};
    AudioDeviceID dev = fd_find_virtual_mic(devName, sizeof(devName));
    if (dev == kAudioObjectUnknown) {
        if (out_err && out_err_cap > 0) {
            strlcpy(
                out_err,
                "未检测到虚拟麦克风设备，请先安装 FastDesk 虚拟麦克风驱动（或 BlackHole 2ch）",
                out_err_cap
            );
        }
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }

    AudioComponentDescription desc = {0};
    desc.componentType = kAudioUnitType_Output;
    desc.componentSubType = kAudioUnitSubType_HALOutput;
    desc.componentManufacturer = kAudioUnitManufacturer_Apple;
    AudioComponent comp = AudioComponentFindNext(NULL, &desc);
    if (!comp) {
        if (out_err && out_err_cap > 0) strlcpy(out_err, "找不到 CoreAudio HALOutput 组件", out_err_cap);
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }

    AudioUnit unit = NULL;
    OSStatus st = AudioComponentInstanceNew(comp, &unit);
    if (st != noErr || !unit) {
        if (out_err && out_err_cap > 0) snprintf(out_err, out_err_cap, "无法创建 AudioUnit (%d)", (int)st);
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }

    UInt32 enableOut = 1;
    UInt32 enableIn = 0;
    AudioUnitSetProperty(unit, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Output, 0, &enableOut, sizeof(enableOut));
    AudioUnitSetProperty(unit, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Input, 1, &enableIn, sizeof(enableIn));

    st = AudioUnitSetProperty(unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &dev, sizeof(dev));
    if (st != noErr) {
        AudioComponentInstanceDispose(unit);
        if (out_err && out_err_cap > 0) snprintf(out_err, out_err_cap, "绑定虚拟麦克风输出失败 (%d)", (int)st);
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }

    AudioStreamBasicDescription hwFmt = {0};
    UInt32 fmtSize = sizeof(hwFmt);
    st = AudioUnitGetProperty(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 0, &hwFmt, &fmtSize);
    if (st != noErr || hwFmt.mSampleRate <= 0.0 || hwFmt.mChannelsPerFrame == 0) {
        hwFmt.mSampleRate = 48000.0;
        hwFmt.mChannelsPerFrame = 2;
    }

    AudioStreamBasicDescription inFmt = {0};
    inFmt.mSampleRate = hwFmt.mSampleRate;
    inFmt.mFormatID = kAudioFormatLinearPCM;
    inFmt.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked | kAudioFormatFlagIsNonInterleaved;
    inFmt.mFramesPerPacket = 1;
    inFmt.mChannelsPerFrame = hwFmt.mChannelsPerFrame;
    inFmt.mBitsPerChannel = 32;
    inFmt.mBytesPerFrame = 4;
    inFmt.mBytesPerPacket = 4;
    bool interleaved = false;

    st = AudioUnitSetProperty(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &inFmt, sizeof(inFmt));
    if (st != noErr) {
        inFmt.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
        inFmt.mBytesPerFrame = 4 * hwFmt.mChannelsPerFrame;
        inFmt.mBytesPerPacket = inFmt.mBytesPerFrame;
        interleaved = true;
        st = AudioUnitSetProperty(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &inFmt, sizeof(inFmt));
    }
    if (st != noErr) {
        AudioComponentInstanceDispose(unit);
        if (out_err && out_err_cap > 0) snprintf(out_err, out_err_cap, "配置虚拟麦克风音频格式失败 (%d)", (int)st);
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }

    AURenderCallbackStruct cb = { fd_mic_render_cb, NULL };
    st = AudioUnitSetProperty(unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &cb, sizeof(cb));
    if (st != noErr) {
        AudioComponentInstanceDispose(unit);
        if (out_err && out_err_cap > 0) snprintf(out_err, out_err_cap, "注册虚拟麦克风回调失败 (%d)", (int)st);
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }

    gDeviceRate = inFmt.mSampleRate;
    gDeviceChannels = inFmt.mChannelsPerFrame;
    gDeviceInterleaved = interleaved;
    gLastSample = 0.0f;
    gResamplePrev = 0.0f;
    gResampleFrac = 0.0;
    gResampleInRate = 0;
    atomic_store_explicit(&gRingRead, 0, memory_order_relaxed);
    atomic_store_explicit(&gRingWrite, 0, memory_order_relaxed);

    st = AudioUnitInitialize(unit);
    if (st != noErr) {
        AudioComponentInstanceDispose(unit);
        if (out_err && out_err_cap > 0) snprintf(out_err, out_err_cap, "初始化虚拟麦克风失败 (%d)", (int)st);
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }
    st = AudioOutputUnitStart(unit);
    if (st != noErr) {
        AudioUnitUninitialize(unit);
        AudioComponentInstanceDispose(unit);
        if (out_err && out_err_cap > 0) snprintf(out_err, out_err_cap, "启动虚拟麦克风失败 (%d)", (int)st);
        pthread_mutex_unlock(&gMicCtrlLock);
        return 0;
    }

    gMicUnit = unit;
    gVirtualDev = dev;
    strlcpy(gActiveDeviceName, devName, sizeof(gActiveDeviceName));
    atomic_store_explicit(&gMicRunning, true, memory_order_release);

    AudioDeviceID prev = fd_get_default_input_device();
    gPrevDefaultInput = prev;
    gSwitchedDefaultInput = false;
    if (prev != dev) {
        char prevUid[256] = {0};
        char virtUid[256] = {0};
        (void)fd_device_uid(prev, prevUid, sizeof(prevUid));
        (void)fd_device_uid(dev, virtUid, sizeof(virtUid));
        fd_save_mic_takeover_state(prevUid, virtUid);
        if (fd_set_default_input_device(dev)) {
            gSwitchedDefaultInput = true;
            if (!gMicAtexitRegistered) {
                gMicAtexitRegistered = true;
                atexit(fd_mic_atexit_restore);
            }
        } else {
            fd_clear_mic_takeover_state();
        }
    }

    if (out_name && out_name_cap > 0) {
        strlcpy(out_name, gActiveDeviceName, out_name_cap);
    }
    pthread_mutex_unlock(&gMicCtrlLock);
    return 1;
}

void fd_host_mac_mic_push(uint32_t sample_rate, uint8_t channels, const int16_t *pcm, size_t sample_count) {
    if (!pcm || sample_count == 0 || sample_rate < 8000 || sample_rate > 48000) return;
    if (!atomic_load_explicit(&gMicRunning, memory_order_acquire)) return;

    size_t ch = channels >= 2 ? 2 : 1;
    size_t frames = sample_count / ch;
    if (frames == 0) return;

    double outRate = gDeviceRate;
    if (outRate <= 0.0) outRate = 48000.0;
    if (gResampleInRate != sample_rate) {
        gResampleInRate = sample_rate;
        gResampleFrac = 0.0;
    }

    uint32_t r = atomic_load_explicit(&gRingRead, memory_order_acquire);
    uint32_t w = atomic_load_explicit(&gRingWrite, memory_order_relaxed);
    double ratio = (double)sample_rate / outRate;
    double pos = gResampleFrac;
    float prev = gResamplePrev;

    while (pos < (double)frames) {
        int idx = (int)floor(pos);
        double frac = pos - (double)idx;
        float s0, s1;
        if (idx < 0) {
            s0 = prev;
        } else {
            size_t base = (size_t)idx * ch;
            s0 = (ch == 2)
                ? ((float)pcm[base] + (float)pcm[base + 1]) * (0.5f / 32768.0f)
                : (float)pcm[base] * (1.0f / 32768.0f);
        }
        size_t nextIdx = (size_t)(idx + 1);
        if (nextIdx < frames) {
            size_t base = nextIdx * ch;
            s1 = (ch == 2)
                ? ((float)pcm[base] + (float)pcm[base + 1]) * (0.5f / 32768.0f)
                : (float)pcm[base] * (1.0f / 32768.0f);
        } else {
            s1 = s0;
        }
        float outSample = s0 + (float)frac * (s1 - s0);
        if ((w - r) < FD_MIC_RING_CAP - 1u) {
            gRing[w & FD_MIC_RING_MASK] = outSample;
            w++;
        }
        pos += ratio;
    }

    size_t lastBase = (frames - 1) * ch;
    gResamplePrev = (ch == 2)
        ? ((float)pcm[lastBase] + (float)pcm[lastBase + 1]) * (0.5f / 32768.0f)
        : (float)pcm[lastBase] * (1.0f / 32768.0f);
    gResampleFrac = pos - (double)frames;

    atomic_store_explicit(&gRingWrite, w, memory_order_release);
}

void fd_host_mac_mic_stop(void) {
    pthread_mutex_lock(&gMicCtrlLock);
    atomic_store_explicit(&gMicRunning, false, memory_order_release);
    if (gMicUnit != NULL) {
        AudioOutputUnitStop(gMicUnit);
        AudioUnitUninitialize(gMicUnit);
        AudioComponentInstanceDispose(gMicUnit);
        gMicUnit = NULL;
    }
    if (gSwitchedDefaultInput) {
        AudioDeviceID current = fd_get_default_input_device();
        if (current == gVirtualDev) {
            bool restored = false;
            if (gPrevDefaultInput != kAudioObjectUnknown) {
                restored = fd_set_default_input_device(gPrevDefaultInput);
            }
            if (!restored) {
                AudioDeviceID builtin = fd_find_input_device_by_uid("BuiltInMicrophoneDevice");
                if (builtin != kAudioObjectUnknown) {
                    (void)fd_set_default_input_device(builtin);
                }
            }
        }
    }
    fd_clear_mic_takeover_state();
    gSwitchedDefaultInput = false;
    gPrevDefaultInput = kAudioObjectUnknown;
    gVirtualDev = kAudioObjectUnknown;
    gActiveDeviceName[0] = '\0';
    atomic_store_explicit(&gRingRead, 0, memory_order_relaxed);
    atomic_store_explicit(&gRingWrite, 0, memory_order_relaxed);
    pthread_mutex_unlock(&gMicCtrlLock);
}

static void fd_mic_atexit_restore(void) {
    if (atomic_load_explicit(&gMicRunning, memory_order_acquire) || gSwitchedDefaultInput) {
        fd_host_mac_mic_stop();
    }
}

void fd_host_mac_mic_recover_stale(void) {
    pthread_mutex_lock(&gMicCtrlLock);
    if (atomic_load_explicit(&gMicRunning, memory_order_acquire)) {
        pthread_mutex_unlock(&gMicCtrlLock);
        return;
    }
    char path[1024];
    if (!fd_mic_state_path(path, sizeof(path))) {
        pthread_mutex_unlock(&gMicCtrlLock);
        return;
    }
    FILE *fp = fopen(path, "r");
    if (!fp) {
        pthread_mutex_unlock(&gMicCtrlLock);
        return;
    }
    char prevUid[256] = {0};
    char virtUid[256] = {0};
    char line[512];
    while (fgets(line, sizeof(line), fp)) {
        size_t len = strlen(line);
        while (len > 0 && (line[len - 1] == '\n' || line[len - 1] == '\r')) {
            line[--len] = '\0';
        }
        if (strncmp(line, "prev=", 5) == 0) {
            strlcpy(prevUid, line + 5, sizeof(prevUid));
        } else if (strncmp(line, "virtual=", 8) == 0) {
            strlcpy(virtUid, line + 8, sizeof(virtUid));
        }
    }
    fclose(fp);

    AudioDeviceID cur = fd_get_default_input_device();
    char curUid[256] = {0};
    if (cur != kAudioObjectUnknown && fd_device_uid(cur, curUid, sizeof(curUid)) &&
        virtUid[0] && strcmp(curUid, virtUid) == 0) {
        AudioDeviceID target = fd_find_input_device_by_uid(prevUid);
        if (target == kAudioObjectUnknown) {
            target = fd_find_input_device_by_uid("BuiltInMicrophoneDevice");
        }
        if (target != kAudioObjectUnknown && target != cur) {
            (void)fd_set_default_input_device(target);
        }
    }
    unlink(path);
    pthread_mutex_unlock(&gMicCtrlLock);
}
