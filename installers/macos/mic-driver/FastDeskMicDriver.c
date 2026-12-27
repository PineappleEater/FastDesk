// FastDesk Virtual Microphone CoreAudio AudioServerPlugIn (user-space HAL loopback driver).
// Exposes a single virtual audio device ("FastDesk Microphone") with one output stream and one
// input stream. FastDesk host writes decoded phone microphone PCM into the output stream, and
// any macOS app reads it from the input stream with zero kernel extension or custom IPC.

#include <CoreAudio/AudioServerPlugIn.h>
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach_time.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#define kPluginFactoryUUID "D7E4A6F1-5B9C-4E30-9C2E-8F1A4B2D7E51"
#define kDeviceUID "com.fastdesk.FastDeskMicrophone.device"
#define kDeviceModelUID "com.fastdesk.FastDeskMicrophone.model"
#define kDeviceName "FastDesk Microphone"
#define kDeviceManufacturer "FastDesk"

enum {
    kObjectID_PlugIn = kAudioObjectPlugInObject,
    kObjectID_Device = 2,
    kObjectID_Stream_Input = 3,
    kObjectID_Stream_Output = 4,
};

#define kChannelCount 2u
#define kRingFrames 16384u
#define kRingMask (kRingFrames - 1u)
#define kRingPeriodFrames 16384u

static AudioServerPlugInHostRef gHost = NULL;
static os_unfair_lock gStateLock = OS_UNFAIR_LOCK_INIT;
static uint32_t gRefCount = 0;
static uint32_t gIOClients = 0;
static Float64 gSampleRate = 48000.0;
static uint64_t gAnchorHostTime = 0;
static uint64_t gTimeStampSeed = 1;
static Float64 gHostTicksPerFrame = 0.0;

// Timestamp-indexed loopback ring buffer (lock-free between WriteMix and ReadInput).
static float gLoopback[kRingFrames * kChannelCount];
static atomic_uint_fast64_t gLastWrittenFrame = 0;

static void fd_update_host_ticks_per_frame(void) {
    struct mach_timebase_info info;
    mach_timebase_info(&info);
    Float64 hostClockFreq = (Float64)info.denom / (Float64)info.numer * 1000000000.0;
    gHostTicksPerFrame = hostClockFreq / gSampleRate;
}

static HRESULT FD_QueryInterface(void *inDriver, REFIID inUUID, LPVOID *outInterface) {
    (void)inDriver;
    if (!outInterface) return kAudioHardwareIllegalOperationError;
    CFUUIDRef req = CFUUIDCreateFromUUIDBytes(NULL, inUUID);
    if (!req) return kAudioHardwareIllegalOperationError;
    bool match = CFEqual(req, IUnknownUUID) || CFEqual(req, kAudioServerPlugInDriverInterfaceUUID);
    CFRelease(req);
    if (match) {
        os_unfair_lock_lock(&gStateLock);
        gRefCount++;
        os_unfair_lock_unlock(&gStateLock);
        *outInterface = inDriver;
        return S_OK;
    }
    *outInterface = NULL;
    return E_NOINTERFACE;
}

static ULONG FD_AddRef(void *inDriver) {
    (void)inDriver;
    os_unfair_lock_lock(&gStateLock);
    ULONG r = ++gRefCount;
    os_unfair_lock_unlock(&gStateLock);
    return r;
}

static ULONG FD_Release(void *inDriver) {
    (void)inDriver;
    os_unfair_lock_lock(&gStateLock);
    ULONG r = gRefCount > 0 ? --gRefCount : 0;
    os_unfair_lock_unlock(&gStateLock);
    return r;
}

static OSStatus FD_Initialize(AudioServerPlugInDriverRef inDriver, AudioServerPlugInHostRef inHost) {
    (void)inDriver;
    gHost = inHost;
    fd_update_host_ticks_per_frame();
    memset(gLoopback, 0, sizeof(gLoopback));
    atomic_store_explicit(&gLastWrittenFrame, 0, memory_order_relaxed);
    return kAudioHardwareNoError;
}

static OSStatus FD_CreateDevice(AudioServerPlugInDriverRef d, CFDictionaryRef desc, const AudioServerPlugInClientInfo *ci, AudioObjectID *out) {
    (void)d; (void)desc; (void)ci; (void)out;
    return kAudioHardwareUnsupportedOperationError;
}
static OSStatus FD_DestroyDevice(AudioServerPlugInDriverRef d, AudioObjectID id) {
    (void)d; (void)id;
    return kAudioHardwareUnsupportedOperationError;
}
static OSStatus FD_AddDeviceClient(AudioServerPlugInDriverRef d, AudioObjectID id, const AudioServerPlugInClientInfo *ci) {
    (void)d; (void)id; (void)ci;
    return kAudioHardwareNoError;
}
static OSStatus FD_RemoveDeviceClient(AudioServerPlugInDriverRef d, AudioObjectID id, const AudioServerPlugInClientInfo *ci) {
    (void)d; (void)id; (void)ci;
    return kAudioHardwareNoError;
}
static OSStatus FD_PerformDeviceConfigurationChange(AudioServerPlugInDriverRef d, AudioObjectID id, UInt64 action, void *info) {
    (void)d; (void)id; (void)info;
    os_unfair_lock_lock(&gStateLock);
    if (action == 44100 || action == 48000) {
        gSampleRate = (Float64)action;
        fd_update_host_ticks_per_frame();
        gTimeStampSeed++;
    }
    os_unfair_lock_unlock(&gStateLock);
    return kAudioHardwareNoError;
}
static OSStatus FD_AbortDeviceConfigurationChange(AudioServerPlugInDriverRef d, AudioObjectID id, UInt64 action, void *info) {
    (void)d; (void)id; (void)action; (void)info;
    return kAudioHardwareNoError;
}

static AudioStreamBasicDescription fd_stream_asbd(void) {
    AudioStreamBasicDescription f = {0};
    f.mSampleRate = gSampleRate;
    f.mFormatID = kAudioFormatLinearPCM;
    f.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    f.mBytesPerPacket = sizeof(float) * kChannelCount;
    f.mFramesPerPacket = 1;
    f.mBytesPerFrame = sizeof(float) * kChannelCount;
    f.mChannelsPerFrame = kChannelCount;
    f.mBitsPerChannel = 32;
    return f;
}

static Boolean FD_HasProperty(AudioServerPlugInDriverRef d, AudioObjectID obj, pid_t pid, const AudioObjectPropertyAddress *addr) {
    (void)d; (void)pid;
    if (!addr) return false;
    switch (obj) {
        case kObjectID_PlugIn:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyManufacturer:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioPlugInPropertyDeviceList:
                case kAudioPlugInPropertyTranslateUIDToDevice:
                case kAudioPlugInPropertyResourceBundle:
                    return true;
                default: return false;
            }
        case kObjectID_Device:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyName:
                case kAudioObjectPropertyManufacturer:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioDevicePropertyDeviceUID:
                case kAudioDevicePropertyModelUID:
                case kAudioDevicePropertyTransportType:
                case kAudioDevicePropertyRelatedDevices:
                case kAudioDevicePropertyClockDomain:
                case kAudioDevicePropertyDeviceIsAlive:
                case kAudioDevicePropertyDeviceIsRunning:
                case kAudioDevicePropertyDeviceCanBeDefaultDevice:
                case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
                case kAudioDevicePropertyLatency:
                case kAudioDevicePropertyStreams:
                case kAudioObjectPropertyControlList:
                case kAudioDevicePropertySafetyOffset:
                case kAudioDevicePropertyNominalSampleRate:
                case kAudioDevicePropertyAvailableNominalSampleRates:
                case kAudioDevicePropertyIsHidden:
                case kAudioDevicePropertyZeroTimeStampPeriod:
                case kAudioDevicePropertyPreferredChannelsForStereo:
                case kAudioDevicePropertyPreferredChannelLayout:
                    return true;
                default: return false;
            }
        case kObjectID_Stream_Input:
        case kObjectID_Stream_Output:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioStreamPropertyIsActive:
                case kAudioStreamPropertyDirection:
                case kAudioStreamPropertyTerminalType:
                case kAudioStreamPropertyStartingChannel:
                case kAudioStreamPropertyLatency:
                case kAudioStreamPropertyVirtualFormat:
                case kAudioStreamPropertyPhysicalFormat:
                case kAudioStreamPropertyAvailableVirtualFormats:
                case kAudioStreamPropertyAvailablePhysicalFormats:
                    return true;
                default: return false;
            }
        default:
            return false;
    }
}

static OSStatus FD_IsPropertySettable(AudioServerPlugInDriverRef d, AudioObjectID obj, pid_t pid, const AudioObjectPropertyAddress *addr, Boolean *outSettable) {
    (void)d; (void)pid;
    if (!addr || !outSettable) return kAudioHardwareIllegalOperationError;
    *outSettable = (obj == kObjectID_Device && addr->mSelector == kAudioDevicePropertyNominalSampleRate);
    return kAudioHardwareNoError;
}

static OSStatus FD_GetPropertyDataSize(AudioServerPlugInDriverRef d, AudioObjectID obj, pid_t pid, const AudioObjectPropertyAddress *addr, UInt32 qSize, const void *qData, UInt32 *outSize) {
    (void)d; (void)pid; (void)qSize; (void)qData;
    if (!addr || !outSize) return kAudioHardwareIllegalOperationError;
    switch (obj) {
        case kObjectID_PlugIn:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass: *outSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioPlugInPropertyDeviceList:
                case kAudioPlugInPropertyTranslateUIDToDevice: *outSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyManufacturer:
                case kAudioPlugInPropertyResourceBundle: *outSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                default: return kAudioHardwareUnknownPropertyError;
            }
        case kObjectID_Device:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass: *outSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                case kAudioDevicePropertyRelatedDevices: *outSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyName:
                case kAudioObjectPropertyManufacturer:
                case kAudioDevicePropertyDeviceUID:
                case kAudioDevicePropertyModelUID: *outSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                case kAudioDevicePropertyStreams:
                    if (addr->mScope == kAudioObjectPropertyScopeInput || addr->mScope == kAudioObjectPropertyScopeOutput) {
                        *outSize = sizeof(AudioObjectID);
                    } else {
                        *outSize = 2 * sizeof(AudioObjectID);
                    }
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyControlList: *outSize = 0; return kAudioHardwareNoError;
                case kAudioDevicePropertyTransportType:
                case kAudioDevicePropertyClockDomain:
                case kAudioDevicePropertyDeviceIsAlive:
                case kAudioDevicePropertyDeviceIsRunning:
                case kAudioDevicePropertyDeviceCanBeDefaultDevice:
                case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
                case kAudioDevicePropertyLatency:
                case kAudioDevicePropertySafetyOffset:
                case kAudioDevicePropertyIsHidden:
                case kAudioDevicePropertyZeroTimeStampPeriod: *outSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioDevicePropertyNominalSampleRate: *outSize = sizeof(Float64); return kAudioHardwareNoError;
                case kAudioDevicePropertyAvailableNominalSampleRates: *outSize = 2 * sizeof(AudioValueRange); return kAudioHardwareNoError;
                case kAudioDevicePropertyPreferredChannelsForStereo: *outSize = 2 * sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioDevicePropertyPreferredChannelLayout:
                    *outSize = offsetof(AudioChannelLayout, mChannelDescriptions) + kChannelCount * sizeof(AudioChannelDescription);
                    return kAudioHardwareNoError;
                default: return kAudioHardwareUnknownPropertyError;
            }
        case kObjectID_Stream_Input:
        case kObjectID_Stream_Output:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass: *outSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner: *outSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioStreamPropertyIsActive:
                case kAudioStreamPropertyDirection:
                case kAudioStreamPropertyTerminalType:
                case kAudioStreamPropertyStartingChannel:
                case kAudioStreamPropertyLatency: *outSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioStreamPropertyVirtualFormat:
                case kAudioStreamPropertyPhysicalFormat: *outSize = sizeof(AudioStreamBasicDescription); return kAudioHardwareNoError;
                case kAudioStreamPropertyAvailableVirtualFormats:
                case kAudioStreamPropertyAvailablePhysicalFormats: *outSize = 2 * sizeof(AudioStreamRangedDescription); return kAudioHardwareNoError;
                default: return kAudioHardwareUnknownPropertyError;
            }
        default:
            return kAudioHardwareBadObjectError;
    }
}

static OSStatus FD_GetPropertyData(AudioServerPlugInDriverRef d, AudioObjectID obj, pid_t pid, const AudioObjectPropertyAddress *addr, UInt32 qSize, const void *qData, UInt32 inDataSize, UInt32 *outDataSize, void *outData) {
    (void)d; (void)pid;
    if (!addr || !outDataSize || !outData) return kAudioHardwareIllegalOperationError;
    switch (obj) {
        case kObjectID_PlugIn:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass: *(AudioClassID *)outData = kAudioObjectClassID; *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyClass: *(AudioClassID *)outData = kAudioPlugInClassID; *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner: *(AudioObjectID *)outData = kAudioObjectUnknown; *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyManufacturer: *(CFStringRef *)outData = CFSTR(kDeviceManufacturer); *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                case kAudioPlugInPropertyDeviceList:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *(AudioObjectID *)outData = kObjectID_Device;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioPlugInPropertyTranslateUIDToDevice:
                    if (qSize != sizeof(CFStringRef) || !qData) return kAudioHardwareBadPropertySizeError;
                    *(AudioObjectID *)outData = CFEqual(*(CFStringRef *)qData, CFSTR(kDeviceUID)) ? kObjectID_Device : kAudioObjectUnknown;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioPlugInPropertyResourceBundle: *(CFStringRef *)outData = CFSTR(""); *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                default: return kAudioHardwareUnknownPropertyError;
            }
        case kObjectID_Device:
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass: *(AudioClassID *)outData = kAudioObjectClassID; *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyClass: *(AudioClassID *)outData = kAudioDeviceClassID; *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner: *(AudioObjectID *)outData = kObjectID_PlugIn; *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyName: *(CFStringRef *)outData = CFSTR(kDeviceName); *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioObjectPropertyManufacturer: *(CFStringRef *)outData = CFSTR(kDeviceManufacturer); *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceUID: *(CFStringRef *)outData = CFSTR(kDeviceUID); *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioDevicePropertyModelUID: *(CFStringRef *)outData = CFSTR(kDeviceModelUID); *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioDevicePropertyTransportType: *(UInt32 *)outData = kAudioDeviceTransportTypeVirtual; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioDevicePropertyRelatedDevices: *(AudioObjectID *)outData = kObjectID_Device; *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioDevicePropertyClockDomain: *(UInt32 *)outData = 0; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceIsAlive: *(UInt32 *)outData = 1; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceIsRunning:
                    os_unfair_lock_lock(&gStateLock);
                    *(UInt32 *)outData = gIOClients > 0 ? 1 : 0;
                    os_unfair_lock_unlock(&gStateLock);
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceCanBeDefaultDevice:
                    // Allow default INPUT selection, avoid taking default output/system speakers.
                    *(UInt32 *)outData = (addr->mScope == kAudioObjectPropertyScopeInput) ? 1 : 0;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
                    *(UInt32 *)outData = 0;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyLatency:
                case kAudioDevicePropertySafetyOffset:
                case kAudioDevicePropertyIsHidden:
                    *(UInt32 *)outData = 0;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyZeroTimeStampPeriod:
                    *(UInt32 *)outData = kRingPeriodFrames;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                case kAudioDevicePropertyStreams: {
                    AudioObjectID *ids = (AudioObjectID *)outData;
                    if (addr->mScope == kAudioObjectPropertyScopeInput) {
                        ids[0] = kObjectID_Stream_Input;
                        *outDataSize = sizeof(AudioObjectID);
                    } else if (addr->mScope == kAudioObjectPropertyScopeOutput) {
                        ids[0] = kObjectID_Stream_Output;
                        *outDataSize = sizeof(AudioObjectID);
                    } else {
                        UInt32 n = inDataSize / sizeof(AudioObjectID);
                        if (n >= 1) ids[0] = kObjectID_Stream_Input;
                        if (n >= 2) ids[1] = kObjectID_Stream_Output;
                        *outDataSize = (n >= 2 ? 2 : n) * sizeof(AudioObjectID);
                    }
                    return kAudioHardwareNoError;
                }
                case kAudioObjectPropertyControlList:
                    *outDataSize = 0;
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyNominalSampleRate:
                    os_unfair_lock_lock(&gStateLock);
                    *(Float64 *)outData = gSampleRate;
                    os_unfair_lock_unlock(&gStateLock);
                    *outDataSize = sizeof(Float64);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyAvailableNominalSampleRates: {
                    AudioValueRange *r = (AudioValueRange *)outData;
                    r[0] = (AudioValueRange){ 44100.0, 44100.0 };
                    r[1] = (AudioValueRange){ 48000.0, 48000.0 };
                    *outDataSize = 2 * sizeof(AudioValueRange);
                    return kAudioHardwareNoError;
                }
                case kAudioDevicePropertyPreferredChannelsForStereo: {
                    UInt32 *ch = (UInt32 *)outData;
                    ch[0] = 1; ch[1] = 2;
                    *outDataSize = 2 * sizeof(UInt32);
                    return kAudioHardwareNoError;
                }
                case kAudioDevicePropertyPreferredChannelLayout: {
                    AudioChannelLayout *layout = (AudioChannelLayout *)outData;
                    layout->mChannelLayoutTag = kAudioChannelLayoutTag_UseChannelDescriptions;
                    layout->mChannelBitmap = 0;
                    layout->mNumberChannelDescriptions = kChannelCount;
                    for (UInt32 i = 0; i < kChannelCount; i++) {
                        layout->mChannelDescriptions[i].mChannelLabel = (i == 0) ? kAudioChannelLabel_Left : kAudioChannelLabel_Right;
                        layout->mChannelDescriptions[i].mChannelFlags = 0;
                    }
                    *outDataSize = offsetof(AudioChannelLayout, mChannelDescriptions) + kChannelCount * sizeof(AudioChannelDescription);
                    return kAudioHardwareNoError;
                }
                default: return kAudioHardwareUnknownPropertyError;
            }
        case kObjectID_Stream_Input:
        case kObjectID_Stream_Output: {
            bool isInput = (obj == kObjectID_Stream_Input);
            switch (addr->mSelector) {
                case kAudioObjectPropertyBaseClass: *(AudioClassID *)outData = kAudioObjectClassID; *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyClass: *(AudioClassID *)outData = kAudioStreamClassID; *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner: *(AudioObjectID *)outData = kObjectID_Device; *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioStreamPropertyIsActive: *(UInt32 *)outData = 1; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioStreamPropertyDirection: *(UInt32 *)outData = isInput ? 1 : 0; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioStreamPropertyTerminalType: *(UInt32 *)outData = isInput ? kAudioStreamTerminalTypeMicrophone : kAudioStreamTerminalTypeSpeaker; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioStreamPropertyStartingChannel: *(UInt32 *)outData = 1; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioStreamPropertyLatency: *(UInt32 *)outData = 0; *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioStreamPropertyVirtualFormat:
                case kAudioStreamPropertyPhysicalFormat:
                    *(AudioStreamBasicDescription *)outData = fd_stream_asbd();
                    *outDataSize = sizeof(AudioStreamBasicDescription);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyAvailableVirtualFormats:
                case kAudioStreamPropertyAvailablePhysicalFormats: {
                    AudioStreamRangedDescription *rd = (AudioStreamRangedDescription *)outData;
                    AudioStreamBasicDescription base = fd_stream_asbd();
                    base.mSampleRate = 44100.0;
                    rd[0].mFormat = base;
                    rd[0].mSampleRateRange = (AudioValueRange){ 44100.0, 44100.0 };
                    base.mSampleRate = 48000.0;
                    rd[1].mFormat = base;
                    rd[1].mSampleRateRange = (AudioValueRange){ 48000.0, 48000.0 };
                    *outDataSize = 2 * sizeof(AudioStreamRangedDescription);
                    return kAudioHardwareNoError;
                }
                default: return kAudioHardwareUnknownPropertyError;
            }
        }
        default:
            return kAudioHardwareBadObjectError;
    }
}

static OSStatus FD_SetPropertyData(AudioServerPlugInDriverRef d, AudioObjectID obj, pid_t pid, const AudioObjectPropertyAddress *addr, UInt32 qSize, const void *qData, UInt32 inSize, const void *inData) {
    (void)d; (void)pid; (void)qSize; (void)qData;
    if (obj == kObjectID_Device && addr && addr->mSelector == kAudioDevicePropertyNominalSampleRate && inSize == sizeof(Float64) && inData) {
        Float64 rate = *(const Float64 *)inData;
        if (rate != 44100.0 && rate != 48000.0) return kAudioDeviceUnsupportedFormatError;
        if (gHost) {
            gHost->RequestDeviceConfigurationChange(gHost, kObjectID_Device, (UInt64)rate, NULL);
        }
        return kAudioHardwareNoError;
    }
    return kAudioHardwareUnknownPropertyError;
}

static OSStatus FD_StartIO(AudioServerPlugInDriverRef d, AudioObjectID id, UInt32 cid) {
    (void)d; (void)id; (void)cid;
    os_unfair_lock_lock(&gStateLock);
    if (gIOClients == 0) {
        gAnchorHostTime = mach_absolute_time();
        memset(gLoopback, 0, sizeof(gLoopback));
        atomic_store_explicit(&gLastWrittenFrame, 0, memory_order_release);
    }
    gIOClients++;
    os_unfair_lock_unlock(&gStateLock);
    return kAudioHardwareNoError;
}

static OSStatus FD_StopIO(AudioServerPlugInDriverRef d, AudioObjectID id, UInt32 cid) {
    (void)d; (void)id; (void)cid;
    os_unfair_lock_lock(&gStateLock);
    if (gIOClients > 0) gIOClients--;
    if (gIOClients == 0) {
        memset(gLoopback, 0, sizeof(gLoopback));
        atomic_store_explicit(&gLastWrittenFrame, 0, memory_order_release);
    }
    os_unfair_lock_unlock(&gStateLock);
    return kAudioHardwareNoError;
}

static OSStatus FD_GetZeroTimeStamp(AudioServerPlugInDriverRef d, AudioObjectID id, UInt32 cid, Float64 *outSampleTime, UInt64 *outHostTime, UInt64 *outSeed) {
    (void)d; (void)id; (void)cid;
    uint64_t now = mach_absolute_time();
    Float64 ticksPerRing = gHostTicksPerFrame * (Float64)kRingPeriodFrames;
    uint64_t cycles = (now > gAnchorHostTime && ticksPerRing > 0.0)
        ? (uint64_t)((Float64)(now - gAnchorHostTime) / ticksPerRing)
        : 0;
    *outSampleTime = (Float64)(cycles * kRingPeriodFrames);
    *outHostTime = gAnchorHostTime + (uint64_t)((Float64)cycles * ticksPerRing);
    *outSeed = gTimeStampSeed;
    return kAudioHardwareNoError;
}

static OSStatus FD_WillDoIOOperation(AudioServerPlugInDriverRef d, AudioObjectID id, UInt32 cid, UInt32 op, Boolean *outWillDo, Boolean *outInPlace) {
    (void)d; (void)id; (void)cid;
    bool will = (op == kAudioServerPlugInIOOperationReadInput || op == kAudioServerPlugInIOOperationWriteMix);
    if (outWillDo) *outWillDo = will;
    if (outInPlace) *outInPlace = true;
    return kAudioHardwareNoError;
}

static OSStatus FD_BeginIOOperation(AudioServerPlugInDriverRef d, AudioObjectID id, UInt32 cid, UInt32 op, UInt32 frames, const AudioServerPlugInIOCycleInfo *ci) {
    (void)d; (void)id; (void)cid; (void)op; (void)frames; (void)ci;
    return kAudioHardwareNoError;
}

static OSStatus FD_DoIOOperation(AudioServerPlugInDriverRef d, AudioObjectID id, AudioObjectID sid, UInt32 cid, UInt32 op, UInt32 frames, const AudioServerPlugInIOCycleInfo *ci, void *ioMain, void *ioSec) {
    (void)d; (void)id; (void)sid; (void)cid; (void)ioSec;
    if (!ioMain || !ci || frames == 0) return kAudioHardwareNoError;
    float *buf = (float *)ioMain;

    if (op == kAudioServerPlugInIOOperationWriteMix) {
        uint64_t start = (uint64_t)ci->mOutputTime.mSampleTime;
        for (UInt32 i = 0; i < frames; i++) {
            uint32_t slot = (uint32_t)((start + i) & kRingMask) * kChannelCount;
            gLoopback[slot] = buf[i * kChannelCount];
            gLoopback[slot + 1] = buf[i * kChannelCount + 1];
        }
        atomic_store_explicit(&gLastWrittenFrame, start + frames, memory_order_release);
    } else if (op == kAudioServerPlugInIOOperationReadInput) {
        uint64_t start = (uint64_t)ci->mInputTime.mSampleTime;
        uint64_t lastWritten = atomic_load_explicit(&gLastWrittenFrame, memory_order_acquire);
        // Only output loopback audio when a writer has recently written near this sample window.
        bool fresh = lastWritten > 0 && lastWritten + (kRingFrames / 2) >= start;
        if (!fresh) {
            memset(buf, 0, frames * kChannelCount * sizeof(float));
        } else {
            for (UInt32 i = 0; i < frames; i++) {
                uint64_t f = start + i;
                if (f < lastWritten && (lastWritten - f) < kRingFrames) {
                    uint32_t slot = (uint32_t)(f & kRingMask) * kChannelCount;
                    buf[i * kChannelCount] = gLoopback[slot];
                    buf[i * kChannelCount + 1] = gLoopback[slot + 1];
                } else {
                    buf[i * kChannelCount] = 0.0f;
                    buf[i * kChannelCount + 1] = 0.0f;
                }
            }
        }
    }
    return kAudioHardwareNoError;
}

static OSStatus FD_EndIOOperation(AudioServerPlugInDriverRef d, AudioObjectID id, UInt32 cid, UInt32 op, UInt32 frames, const AudioServerPlugInIOCycleInfo *ci) {
    (void)d; (void)id; (void)cid; (void)op; (void)frames; (void)ci;
    return kAudioHardwareNoError;
}

static AudioServerPlugInDriverInterface gDriverInterface = {
    NULL,
    FD_QueryInterface,
    FD_AddRef,
    FD_Release,
    FD_Initialize,
    FD_CreateDevice,
    FD_DestroyDevice,
    FD_AddDeviceClient,
    FD_RemoveDeviceClient,
    FD_PerformDeviceConfigurationChange,
    FD_AbortDeviceConfigurationChange,
    FD_HasProperty,
    FD_IsPropertySettable,
    FD_GetPropertyDataSize,
    FD_GetPropertyData,
    FD_SetPropertyData,
    FD_StartIO,
    FD_StopIO,
    FD_GetZeroTimeStamp,
    FD_WillDoIOOperation,
    FD_BeginIOOperation,
    FD_DoIOOperation,
    FD_EndIOOperation,
};

static AudioServerPlugInDriverInterface *gDriverInterfacePtr = &gDriverInterface;

void *FastDeskMic_Create(CFAllocatorRef inAllocator, CFUUIDRef inRequestedTypeUUID) {
    (void)inAllocator;
    if (CFEqual(inRequestedTypeUUID, kAudioServerPlugInTypeUUID)) {
        return &gDriverInterfacePtr;
    }
    return NULL;
}
