#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <pthread.h>
#endif

#include <enet/enet.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef void (*fd_enet_packet_cb)(void *ctx, uint8_t channel_id, const uint8_t *data, size_t len);
typedef void (*fd_enet_event_cb)(void *ctx, int event_type); // 1 = connect, 2 = disconnect

typedef struct {
    ENetHost *host;
    ENetPeer *active_peer;
#ifdef _WIN32
    HANDLE thread;
    volatile LONG running;
#else
    pthread_t thread;
    volatile int running;
#endif
    bool thread_started;
    fd_enet_packet_cb packet_cb;
    fd_enet_event_cb event_cb;
    void *ctx;
} FdEnetServer;

static bool fd_enet_is_running(FdEnetServer *srv) {
#ifdef _WIN32
    return InterlockedCompareExchange(&srv->running, 0, 0) != 0;
#else
    return __atomic_load_n(&srv->running, __ATOMIC_ACQUIRE) != 0;
#endif
}

static void fd_enet_run_loop(FdEnetServer *srv) {
    ENetEvent ev;
    while (fd_enet_is_running(srv)) {
        int rc = enet_host_service(srv->host, &ev, 20);
        if (rc < 0) {
            break;
        }
        if (rc == 0) {
            continue;
        }
        switch (ev.type) {
            case ENET_EVENT_TYPE_CONNECT:
                if (srv->active_peer && srv->active_peer != ev.peer) {
                    enet_peer_reset(srv->active_peer);
                }
                srv->active_peer = ev.peer;
                enet_peer_timeout(ev.peer, 2, 10000, 10000);
                if (srv->event_cb) {
                    srv->event_cb(srv->ctx, 1);
                }
                break;
            case ENET_EVENT_TYPE_RECEIVE:
                if (srv->packet_cb && ev.packet && ev.packet->data && ev.packet->dataLength > 0) {
                    srv->packet_cb(srv->ctx, ev.channelID, ev.packet->data, ev.packet->dataLength);
                }
                if (ev.packet) {
                    enet_packet_destroy(ev.packet);
                }
                break;
            case ENET_EVENT_TYPE_DISCONNECT:
                if (ev.peer == srv->active_peer) {
                    srv->active_peer = NULL;
                    if (srv->event_cb) {
                        srv->event_cb(srv->ctx, 2);
                    }
                }
                break;
            default:
                break;
        }
    }
}

#ifdef _WIN32
static DWORD WINAPI fd_enet_thread_proc(LPVOID arg) {
    fd_enet_run_loop((FdEnetServer *)arg);
    return 0;
}
#else
static void *fd_enet_thread_proc(void *arg) {
    fd_enet_run_loop((FdEnetServer *)arg);
    return NULL;
}
#endif

void *fd_host_proto_enet_start(uint16_t port,
                               fd_enet_packet_cb packet_cb,
                               fd_enet_event_cb event_cb,
                               void *ctx) {
#ifdef _WIN32
    static volatile LONG enet_inited = 0;
    if (InterlockedCompareExchange(&enet_inited, 1, 0) == 0) {
        enet_initialize();
    }
#else
    static volatile int enet_inited = 0;
    int expected = 0;
    if (__atomic_compare_exchange_n(&enet_inited, &expected, 1, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) {
        enet_initialize();
    }
#endif

    struct sockaddr_in sin;
    memset(&sin, 0, sizeof(sin));
    sin.sin_family = AF_INET;
    sin.sin_addr.s_addr = INADDR_ANY;
    sin.sin_port = htons(port);

    ENetAddress addr;
    memset(&addr, 0, sizeof(addr));
    memcpy(&addr.address, &sin, sizeof(sin));
    addr.addressLength = sizeof(sin);

    ENetHost *host = enet_host_create(AF_INET, &addr, 4, 16, 0, 0);
    if (!host) {
        return NULL;
    }

    FdEnetServer *srv = (FdEnetServer *)calloc(1, sizeof(FdEnetServer));
    if (!srv) {
        enet_host_destroy(host);
        return NULL;
    }
    srv->host = host;
    srv->packet_cb = packet_cb;
    srv->event_cb = event_cb;
    srv->ctx = ctx;

#ifdef _WIN32
    InterlockedExchange(&srv->running, 1);
    srv->thread = CreateThread(NULL, 0, fd_enet_thread_proc, srv, 0, NULL);
    if (!srv->thread) {
        enet_host_destroy(host);
        free(srv);
        return NULL;
    }
#else
    __atomic_store_n(&srv->running, 1, __ATOMIC_RELEASE);
    if (pthread_create(&srv->thread, NULL, fd_enet_thread_proc, srv) != 0) {
        enet_host_destroy(host);
        free(srv);
        return NULL;
    }
#endif
    srv->thread_started = true;
    return srv;
}

void fd_host_proto_enet_stop(void *handle) {
    if (!handle) return;
    FdEnetServer *srv = (FdEnetServer *)handle;
#ifdef _WIN32
    InterlockedExchange(&srv->running, 0);
    if (srv->thread_started && srv->thread) {
        WaitForSingleObject(srv->thread, 3000);
        CloseHandle(srv->thread);
        srv->thread = NULL;
        srv->thread_started = false;
    }
#else
    __atomic_store_n(&srv->running, 0, __ATOMIC_RELEASE);
    if (srv->thread_started) {
        pthread_join(srv->thread, NULL);
        srv->thread_started = false;
    }
#endif
    if (srv->host) {
        enet_host_destroy(srv->host);
        srv->host = NULL;
    }
    free(srv);
}
