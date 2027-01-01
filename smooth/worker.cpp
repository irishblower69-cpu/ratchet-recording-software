// Draws in-between frames on one graphics card, with RIFE (github.com/nihui/rife-ncnn-vulkan). No picture files: frames go through pipes.
//   smooth-worker --list              one line per card: number, kind (0 separate card, 1 built into the processor), name
//   smooth-worker CARD WIDTH HEIGHT   reads commands, writes frames (BGR, 3 bytes per pixel) in the order they were asked for
// Commands: 'F' + a frame = the next original frame.  'T' + a float from 0 to 1 = draw the frame that far between the last two.
#include <condition_variable>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <stdio.h>
#include <stdlib.h>
#include <thread>
#include <vector>
#include <fcntl.h>
#include <io.h>
#include "gpu.h"
#include "rife.h"

typedef std::shared_ptr<std::vector<unsigned char>> Frame;
struct Job { long long n; Frame a, b; float t; };
static std::mutex m;
static std::condition_variable changed;
static std::deque<Job> jobs;
static std::map<long long, Frame> done;
static long long asked = 0, written = 0;
static bool over = false;
static const int THREADS = 2, AHEAD = 6;

static bool read_all(void* p, size_t n) { return fread(p, 1, n, stdin) == n; }

int wmain(int argc, wchar_t** argv)
{
    ncnn::create_gpu_instance();
    const int cards = ncnn::get_gpu_count();
    if (argc == 2 && !wcscmp(argv[1], L"--list")) {
        for (int i = 0; i < cards; i++) printf("%d\t%d\t%s\n", i, ncnn::get_gpu_info(i).type(), ncnn::get_gpu_info(i).device_name());
        ncnn::destroy_gpu_instance();
        return 0;
    }
    if (argc != 4) return 2;
    const int card = _wtoi(argv[1]), w = _wtoi(argv[2]), h = _wtoi(argv[3]);
    if (card < 0 || card >= cards || w < 1 || h < 1) { fprintf(stderr, "failed: no such graphics card\n"); return 2; }
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
    setvbuf(stdin, 0, _IOFBF, 1 << 20);
    const size_t size = (size_t)w * h * 3;
    {
        RIFE rife(card, false, false, false, 1, false, true);
        if (rife.load(L"rife-v4.6") != 0) { fprintf(stderr, "failed: the model is missing\n"); return 3; }
        std::vector<std::thread> pool;
        for (int i = 0; i < THREADS; i++) pool.emplace_back([&] {
            for (;;) {
                Job j;
                {
                    std::unique_lock<std::mutex> l(m);
                    changed.wait(l, [] { return over || !jobs.empty(); });
                    if (jobs.empty()) return;
                    j = jobs.front();
                    jobs.pop_front();
                }
                Frame o;
                if (j.t <= 0.f) o = j.a;
                else if (j.t >= 1.f) o = j.b;
                else {
                    o = std::make_shared<std::vector<unsigned char>>(size);
                    ncnn::Mat a(w, h, (void*)j.a->data(), (size_t)3, 3), b(w, h, (void*)j.b->data(), (size_t)3, 3), out(w, h, (void*)o->data(), (size_t)3, 3);
                    if (rife.process(a, b, j.t, out) != 0) fprintf(stderr, "failed: a frame could not be drawn\n");
                }
                std::lock_guard<std::mutex> l(m);
                done[j.n] = o;
                changed.notify_all();
            }
        });
        std::thread writer([&] {
            for (;;) {
                Frame o;
                {
                    std::unique_lock<std::mutex> l(m);
                    changed.wait(l, [] { return done.count(written) || (over && written == asked); });
                    if (!done.count(written)) return;
                    o = done[written];
                    done.erase(written);
                }
                if (fwrite(o->data(), 1, size, stdout) != size) exit(4);
                fflush(stdout);
                std::lock_guard<std::mutex> l(m);
                written++;
                changed.notify_all();
            }
        });
        Frame a, b;
        int c;
        while ((c = getchar()) != EOF) {
            if (c == 'F') {
                Frame f = std::make_shared<std::vector<unsigned char>>(size);
                if (!read_all(f->data(), size)) break;
                a = b;
                b = f;
            } else if (c == 'T') {
                float t;
                if (!read_all(&t, 4) || !a || !b) break;
                std::unique_lock<std::mutex> l(m);
                changed.wait(l, [] { return asked - written < AHEAD; });
                jobs.push_back({ asked++, a, b, t });
                changed.notify_all();
            } else break;
        }
        { std::lock_guard<std::mutex> l(m); over = true; }
        changed.notify_all();
        for (auto& t : pool) t.join();
        writer.join();
    }
    ncnn::destroy_gpu_instance();
    return 0;
}
