#include <stdio.h>
#include "shilp_rt.h"

static SlpVal worker_fn(SlpVal arg) {
    int id = (int)arg.as.num;
    SlpVal l = slp_list();
    SlpVal m = slp_map();
    for (int i = 0; i < 64; i++) {
        slp_push(l, slp_num((double)(id * 100 + i)));
        char k[32];
        snprintf(k, sizeof(k), "k_%d_%d", id, i);
        slp_set(m, slp_str(k), slp_num((double)i));
    }
    return slp_num((double)(l.as.list->len + m.as.map->len));
}

int main(void) {
    SlpVal tasks[4];
    for (int i = 0; i < 4; i++) tasks[i] = slp_spawn_fn(worker_fn, slp_num((double)i));
    double total = 0.0;
    for (int i = 0; i < 4; i++) total += slp_join_task(tasks[i]).as.num;
    slp_arena_free_all();
    printf("MT_TOTAL %.0f\n", total);
    return total == 512.0 ? 0 : 1;
}
