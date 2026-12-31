#include <stdio.h>
#include <stdlib.h>

static int g_mode = 0;       /* 1=fail calloc, 2=fail malloc, 3=fail realloc */
static int g_countdown = 0;

static void* fault_malloc(size_t sz) {
    if (g_mode == 2 && --g_countdown <= 0) return NULL;
    return malloc(sz);
}
static void* fault_calloc(size_t n, size_t sz) {
    if (g_mode == 1 && --g_countdown <= 0) return NULL;
    return calloc(n, sz);
}
static void* fault_realloc(void* p, size_t sz) {
    if (g_mode == 3 && --g_countdown <= 0) return NULL;
    return realloc(p, sz);
}

#define SLP_MALLOC(sz) fault_malloc(sz)
#define SLP_CALLOC(n, sz) fault_calloc((n), (sz))
#define SLP_REALLOC(p, sz) fault_realloc((p), (sz))
#include "shilp_rt.h"

static SlpVal dummy_cl(SlpVal env, SlpVal args) { (void)env; return args; }

int main(int argc, char** argv) {
    if (argc < 3) return 2;
    g_mode = atoi(argv[1]);
    g_countdown = atoi(argv[2]);

    SlpVal l = slp_list();
    for (int i = 0; i < 24; i++) slp_push(l, slp_num((double)i));

    SlpVal m = slp_map();
    for (int i = 0; i < 24; i++) {
        char k[16];
        snprintf(k, sizeof(k), "k%d", i);
        slp_set(m, slp_str(k), slp_num((double)i));
    }

    SlpVal cl = slp_closure((void*)dummy_cl, m);
    (void)slp_call_closure_n(cl, 4, slp_num(1), slp_num(2), slp_num(3), slp_num(4));

    slp_arena_free_all();
    return 0;
}
