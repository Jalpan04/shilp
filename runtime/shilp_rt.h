#ifndef SHILP_RT_H
#define SHILP_RT_H

#include <stdio.h>
#include <stdlib.h>
#include <stdarg.h>
#include <string.h>
#include <math.h>
#include <setjmp.h>
#if defined(_MSC_VER)
#define SLP_TLS __declspec(thread)
#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
#define SLP_TLS _Thread_local
#else
#define SLP_TLS __thread
#endif
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winhttp.h>
#include <bcrypt.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#if defined(_MSC_VER)
#pragma comment(lib, "winhttp.lib")
#pragma comment(lib, "bcrypt.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "d3dcompiler.lib")
#endif
#endif

typedef enum {
    SLP_NULL,
    SLP_NUM,
    SLP_STR,
    SLP_BOOL,
    SLP_LIST,
    SLP_MAP,
    SLP_PTR,
    SLP_CLOSURE
} SlpKind;

typedef struct SlpVal SlpVal;

typedef struct {
    SlpVal* items;
    size_t len;
    size_t cap;
} SlpList;

typedef struct {
    char** keys;
    SlpVal* vals;
    size_t len;
    size_t cap;
} SlpMap;

typedef struct {
    void* fn;
    SlpMap* env;
} SlpClosure;

struct SlpVal {
    SlpKind kind;
    union {
        double num;
        char* str;
        int boolean;
        SlpList* list;
        SlpMap* map;
        void* ptr;
        SlpClosure* closure;
    } as;
};

static SLP_TLS jmp_buf* g_slp_try_env = NULL;
static SLP_TLS SlpVal g_slp_last_err;

static SlpVal slp_null(void);
static SlpVal slp_str(const char* s);
static SlpVal slp_ptr(void* p) { SlpVal v; v.kind = SLP_PTR; v.as.ptr = p; return v; }

static SlpVal slp_throw(SlpVal err) {
    g_slp_last_err = err;
    if (g_slp_try_env) longjmp(*g_slp_try_env, 1);
    fprintf(stderr, "Uncaught Shilp error: %s\n", err.kind == SLP_STR ? err.as.str : "(error)");
    exit(1);
    return slp_null();
}

typedef struct {
    const char* type_name;
    const char* method_name;
    int arity;
    void* fn;
} SlpMethodEntry;

#define SLP_MAX_METHODS 256
static SlpMethodEntry g_slp_methods[SLP_MAX_METHODS];
static int g_slp_method_count = 0;

static void slp_register_method(const char* type_name, const char* method_name, int arity, void* fn) {
    if (g_slp_method_count < SLP_MAX_METHODS) {
        g_slp_methods[g_slp_method_count].type_name = type_name;
        g_slp_methods[g_slp_method_count].method_name = method_name;
        g_slp_methods[g_slp_method_count].arity = arity;
        g_slp_methods[g_slp_method_count].fn = fn;
        g_slp_method_count++;
    }
}

static SlpVal slp_call_method(SlpVal recv, const char* method, int argc, SlpVal a1, SlpVal a2, SlpVal a3) {
    if (recv.kind == SLP_MAP && recv.as.map) {
        const char* tname = NULL;
        for (size_t i = 0; i < recv.as.map->len; i++) {
            if (strcmp(recv.as.map->keys[i], "_type") == 0 && recv.as.map->vals[i].kind == SLP_STR) {
                tname = recv.as.map->vals[i].as.str;
                break;
            }
        }
        if (tname) {
            for (int i = 0; i < g_slp_method_count; i++) {
                SlpMethodEntry* e = &g_slp_methods[i];
                if (strcmp(e->type_name, tname) == 0 && strcmp(e->method_name, method) == 0 && e->arity == argc) {
                    if (argc == 1) return ((SlpVal(*)(SlpVal))e->fn)(recv);
                    if (argc == 2) return ((SlpVal(*)(SlpVal, SlpVal))e->fn)(recv, a1);
                    if (argc == 3) return ((SlpVal(*)(SlpVal, SlpVal, SlpVal))e->fn)(recv, a1, a2);
                    if (argc == 4) return ((SlpVal(*)(SlpVal, SlpVal, SlpVal, SlpVal))e->fn)(recv, a1, a2, a3);
                }
            }
        }
    }
    return slp_throw(slp_str("Method not found on value"));
}

static int g_slp_argc = 0;
static char** g_slp_argv = NULL;

typedef struct SlpArenaBlk {
    void* ptr;
    struct SlpArenaBlk* next;
} SlpArenaBlk;
static SlpArenaBlk* g_slp_arena = NULL;

#ifdef _WIN32
static INIT_ONCE g_slp_arena_once = INIT_ONCE_STATIC_INIT;
static CRITICAL_SECTION g_slp_arena_cs;
static BOOL CALLBACK slp_arena_cs_init(PINIT_ONCE o, PVOID p, PVOID* c) {
    (void)o; (void)p; (void)c;
    InitializeCriticalSection(&g_slp_arena_cs);
    return TRUE;
}
static void slp_arena_lock(void) {
    InitOnceExecuteOnce(&g_slp_arena_once, slp_arena_cs_init, NULL, NULL);
    EnterCriticalSection(&g_slp_arena_cs);
}
static void slp_arena_unlock(void) {
    LeaveCriticalSection(&g_slp_arena_cs);
}
#else
#include <sys/stat.h>
static void slp_arena_lock(void) {}
static void slp_arena_unlock(void) {}
#endif

#ifndef SLP_MALLOC
#define SLP_MALLOC(sz) malloc(sz)
#endif
#ifndef SLP_CALLOC
#define SLP_CALLOC(n, sz) calloc((n), (sz))
#endif
#ifndef SLP_REALLOC
#define SLP_REALLOC(p, sz) realloc((p), (sz))
#endif
#ifndef SLP_FREE
#define SLP_FREE(p) free(p)
#endif

static void slp_arena_free_all(void);
static SlpVal slp_list(void);
static SlpVal slp_push(SlpVal l, SlpVal item);

static void slp_oom_abort(void* p, void* b) {
    if (p) SLP_FREE(p);
    if (b) SLP_FREE(b);
    slp_arena_free_all();
    fprintf(stderr, "Out of memory\n");
    exit(1);
}

static void* slp_alloc(size_t sz) {
    void* p = SLP_CALLOC(1, sz ? sz : 1);
    SlpArenaBlk* b = (SlpArenaBlk*)SLP_MALLOC(sizeof(SlpArenaBlk));
    if (!p || !b) slp_oom_abort(p, b);
    b->ptr = p;
    slp_arena_lock();
    b->next = g_slp_arena;
    g_slp_arena = b;
    slp_arena_unlock();
    return p;
}

static void* slp_realloc(void* old_ptr, size_t new_sz) {
    if (!old_ptr) return slp_alloc(new_sz);
    size_t sz = new_sz ? new_sz : 1;
    slp_arena_lock();
    SlpArenaBlk* cur = g_slp_arena;
    while (cur) {
        if (cur->ptr == old_ptr) {
            void* np = SLP_REALLOC(old_ptr, sz);
            if (!np) {
                slp_arena_unlock();
                slp_oom_abort(NULL, NULL);
            }
            cur->ptr = np;
            slp_arena_unlock();
            return np;
        }
        cur = cur->next;
    }
    slp_arena_unlock();
    void* np = SLP_REALLOC(old_ptr, sz);
    SlpArenaBlk* b = (SlpArenaBlk*)SLP_MALLOC(sizeof(SlpArenaBlk));
    if (!np || !b) slp_oom_abort(np ? np : old_ptr, b);
    b->ptr = np;
    slp_arena_lock();
    b->next = g_slp_arena;
    g_slp_arena = b;
    slp_arena_unlock();
    return np;
}

static void slp_arena_free_all(void) {
    slp_arena_lock();
    while (g_slp_arena) {
        SlpArenaBlk* n = g_slp_arena->next;
        SLP_FREE(g_slp_arena->ptr);
        SLP_FREE(g_slp_arena);
        g_slp_arena = n;
    }
    slp_arena_unlock();
}

static SlpVal slp_null(void) { SlpVal v; v.kind = SLP_NULL; return v; }
static SlpVal slp_num(double n) { SlpVal v; v.kind = SLP_NUM; v.as.num = n; return v; }
static SlpVal slp_bool(int b) { SlpVal v; v.kind = SLP_BOOL; v.as.boolean = b ? 1 : 0; return v; }

static SlpVal slp_str(const char* s) {
    SlpVal v;
    v.kind = SLP_STR;
    size_t n = strlen(s);
    v.as.str = (char*)slp_alloc(n + 1);
    memcpy(v.as.str, s, n + 1);
    return v;
}

static SlpVal slp_list(void) {
    SlpVal v;
    v.kind = SLP_LIST;
    v.as.list = (SlpList*)slp_alloc(sizeof(SlpList));
    return v;
}

static SlpVal slp_map(void) {
    SlpVal v;
    v.kind = SLP_MAP;
    v.as.map = (SlpMap*)slp_alloc(sizeof(SlpMap));
    return v;
}

static SlpVal slp_closure(void* fn, SlpVal env_map) {
    SlpVal v;
    v.kind = SLP_CLOSURE;
    v.as.closure = (SlpClosure*)slp_alloc(sizeof(SlpClosure));
    v.as.closure->fn = fn;
    v.as.closure->env = env_map.kind == SLP_MAP ? env_map.as.map : NULL;
    return v;
}

static SlpVal slp_call_closure_n(SlpVal cl, int argc, ...) {
    if (cl.kind != SLP_CLOSURE || !cl.as.closure) {
        return slp_throw(slp_str("Value is not a closure"));
    }
    SlpVal env_v;
    env_v.kind = SLP_MAP;
    env_v.as.map = cl.as.closure->env;
    SlpVal args_l = slp_list();
    va_list ap;
    va_start(ap, argc);
    for (int i = 0; i < argc; i++) slp_push(args_l, va_arg(ap, SlpVal));
    va_end(ap);
    return ((SlpVal(*)(SlpVal, SlpVal))cl.as.closure->fn)(env_v, args_l);
}

static int slp_truthy(SlpVal v) {
    switch (v.kind) {
        case SLP_BOOL: return v.as.boolean;
        case SLP_NUM:  return v.as.num != 0.0;
        case SLP_STR:  return v.as.str[0] != '\0';
        case SLP_LIST: return v.as.list->len > 0;
        case SLP_MAP:  return v.as.map->len > 0;
        default:       return 0;
    }
}

static char* slp_to_cstr(SlpVal v) {
    char buf[128];
    if (v.kind == SLP_STR) return v.as.str;
    if (v.kind == SLP_NUM) {
        if (fabs(v.as.num - (double)(long long)v.as.num) < 1e-9)
            snprintf(buf, sizeof(buf), "%lld", (long long)v.as.num);
        else
            snprintf(buf, sizeof(buf), "%g", v.as.num);
        return slp_str(buf).as.str;
    }
    if (v.kind == SLP_BOOL) return v.as.boolean ? "true" : "false";
    if (v.kind == SLP_NULL) return "null";
    if (v.kind == SLP_LIST) {
        size_t cap = 16, pos = 1;
        char* out = (char*)slp_alloc(cap);
        out[0] = '[';
        for (size_t i = 0; i < v.as.list->len; i++) {
            const char* p = slp_to_cstr(v.as.list->items[i]);
            size_t pl = strlen(p);
            size_t need = pos + pl + 4;
            if (need > cap) {
                while (cap < need) cap *= 2;
                char* nb = (char*)slp_alloc(cap);
                memcpy(nb, out, pos);
                out = nb;
            }
            if (i > 0) { out[pos++] = ','; out[pos++] = ' '; }
            memcpy(out + pos, p, pl);
            pos += pl;
        }
        out[pos++] = ']';
        out[pos] = '\0';
        return out;
    }
    if (v.kind == SLP_PTR) {
        snprintf(buf, sizeof(buf), "<ptr:%p>", v.as.ptr);
        return slp_str(buf).as.str;
    }
    return "<map>";
}

static SlpVal slp_str_fn(SlpVal v) { return slp_str(slp_to_cstr(v)); }

static SlpVal slp_num_fn(SlpVal v) {
    if (v.kind == SLP_NUM) return v;
    if (v.kind == SLP_STR) return slp_num(strtod(v.as.str, NULL));
    return slp_num(0.0);
}

static SlpVal slp_add(SlpVal a, SlpVal b) {
    if (a.kind == SLP_NUM && b.kind == SLP_NUM) return slp_num(a.as.num + b.as.num);
    const char* sa = slp_to_cstr(a);
    const char* sb = slp_to_cstr(b);
    size_t la = strlen(sa), lb = strlen(sb);
    char* out = (char*)slp_alloc(la + lb + 1);
    memcpy(out, sa, la);
    memcpy(out + la, sb, lb + 1);
    SlpVal v; v.kind = SLP_STR; v.as.str = out; return v;
}

static SlpVal slp_sub(SlpVal a, SlpVal b) { return slp_num(a.as.num - b.as.num); }
static SlpVal slp_mul(SlpVal a, SlpVal b) { return slp_num(a.as.num * b.as.num); }
static SlpVal slp_div(SlpVal a, SlpVal b) { return slp_num(a.as.num / b.as.num); }
static SlpVal slp_mod(SlpVal a, SlpVal b) { return slp_num((double)((long long)a.as.num % (long long)b.as.num)); }
static SlpVal slp_neg(SlpVal a) { return slp_num(-a.as.num); }
static SlpVal slp_not(SlpVal a) { return slp_bool(!slp_truthy(a)); }

static SlpVal slp_eq(SlpVal a, SlpVal b) {
    if (a.kind != b.kind) return slp_bool(0);
    if (a.kind == SLP_NUM) return slp_bool(fabs(a.as.num - b.as.num) < 1e-9);
    if (a.kind == SLP_STR) return slp_bool(strcmp(a.as.str, b.as.str) == 0);
    if (a.kind == SLP_BOOL) return slp_bool(a.as.boolean == b.as.boolean);
    if (a.kind == SLP_PTR) return slp_bool(a.as.ptr == b.as.ptr);
    if (a.kind == SLP_LIST) {
        if (a.as.list->len != b.as.list->len) return slp_bool(0);
        for (size_t i = 0; i < a.as.list->len; i++) {
            if (!slp_eq(a.as.list->items[i], b.as.list->items[i]).as.boolean) return slp_bool(0);
        }
        return slp_bool(1);
    }
    if (a.kind == SLP_MAP) {
        if (a.as.map->len != b.as.map->len) return slp_bool(0);
        for (size_t i = 0; i < a.as.map->len; i++) {
            int found = 0;
            for (size_t j = 0; j < b.as.map->len; j++) {
                if (strcmp(a.as.map->keys[i], b.as.map->keys[j]) == 0) {
                    if (!slp_eq(a.as.map->vals[i], b.as.map->vals[j]).as.boolean) return slp_bool(0);
                    found = 1;
                    break;
                }
            }
            if (!found) return slp_bool(0);
        }
        return slp_bool(1);
    }
    return slp_bool(a.kind == SLP_NULL);
}

static SlpVal slp_ne(SlpVal a, SlpVal b) { return slp_bool(!slp_eq(a, b).as.boolean); }

static int slp_cmp(SlpVal a, SlpVal b) {
    if (a.kind == SLP_STR && b.kind == SLP_STR) return strcmp(a.as.str, b.as.str);
    if (a.kind == SLP_NUM && b.kind == SLP_NUM) {
        if (a.as.num < b.as.num) return -1;
        if (a.as.num > b.as.num) return 1;
        return 0;
    }
    slp_throw(slp_str("Type error: cannot compare incompatible values"));
    return 0;
}

static SlpVal slp_lt(SlpVal a, SlpVal b) { return slp_bool(slp_cmp(a, b) < 0); }
static SlpVal slp_le(SlpVal a, SlpVal b) { return slp_bool(slp_cmp(a, b) <= 0); }
static SlpVal slp_gt(SlpVal a, SlpVal b) { return slp_bool(slp_cmp(a, b) > 0); }
static SlpVal slp_ge(SlpVal a, SlpVal b) { return slp_bool(slp_cmp(a, b) >= 0); }

static SlpVal slp_len(SlpVal v) {
    if (v.kind == SLP_STR) return slp_num((double)strlen(v.as.str));
    if (v.kind == SLP_LIST) return slp_num((double)v.as.list->len);
    if (v.kind == SLP_MAP) return slp_num((double)v.as.map->len);
    return slp_num(0.0);
}

static SlpVal slp_push(SlpVal l, SlpVal item) {
    if (l.kind == SLP_LIST) {
        SlpList* lst = l.as.list;
        if (lst->len >= lst->cap) {
            lst->cap = lst->cap ? lst->cap * 2 : 8;
            lst->items = (SlpVal*)slp_realloc(lst->items, lst->cap * sizeof(SlpVal));
        }
        lst->items[lst->len++] = item;
    }
    return slp_null();
}

static SlpVal slp_get(SlpVal obj, SlpVal idx) {
    if (obj.kind == SLP_LIST && idx.kind == SLP_NUM) {
        long long n = (long long)idx.as.num;
        if (n < 0) n += (long long)obj.as.list->len;
        if (n >= 0 && (size_t)n < obj.as.list->len) return obj.as.list->items[(size_t)n];
        return slp_null();
    } else if (obj.kind == SLP_STR && idx.kind == SLP_NUM) {
        size_t slen = strlen(obj.as.str);
        long long n = (long long)idx.as.num;
        if (n < 0) n += (long long)slen;
        if (n >= 0 && (size_t)n < slen) {
            char buf[2] = { obj.as.str[(size_t)n], '\0' };
            return slp_str(buf);
        }
        return slp_null();
    } else if (obj.kind == SLP_MAP && idx.kind == SLP_STR) {
        SlpMap* m = obj.as.map;
        for (size_t i = 0; i < m->len; i++) {
            if (strcmp(m->keys[i], idx.as.str) == 0) return m->vals[i];
        }
        return slp_null();
    }
    return slp_throw(slp_str("Invalid index operation"));
}

static void slp_set(SlpVal obj, SlpVal idx, SlpVal val) {
    if (obj.kind == SLP_LIST && idx.kind == SLP_NUM) {
        long long len = (long long)obj.as.list->len;
        long long pos = (long long)idx.as.num;
        if (pos < 0) pos += len;
        if (pos < 0 || pos >= len) {
            slp_throw(slp_str("List index out of bounds"));
            return;
        }
        obj.as.list->items[(size_t)pos] = val;
        return;
    } else if (obj.kind == SLP_MAP && idx.kind == SLP_STR) {
        SlpMap* m = obj.as.map;
        for (size_t i = 0; i < m->len; i++) {
            if (strcmp(m->keys[i], idx.as.str) == 0) { m->vals[i] = val; return; }
        }
        if (m->len >= m->cap) {
            m->cap = m->cap ? m->cap * 2 : 8;
            m->keys = (char**)slp_realloc(m->keys, m->cap * sizeof(char*));
            m->vals = (SlpVal*)slp_realloc(m->vals, m->cap * sizeof(SlpVal));
        }
        m->keys[m->len] = slp_str(idx.as.str).as.str;
        m->vals[m->len] = val;
        m->len++;
        return;
    }
    slp_throw(slp_str("Invalid index assignment target"));
}

static SlpVal slp_has(SlpVal obj, SlpVal key) {
    if (obj.kind == SLP_MAP && key.kind == SLP_STR) {
        SlpMap* m = obj.as.map;
        for (size_t i = 0; i < m->len; i++) {
            if (strcmp(m->keys[i], key.as.str) == 0) return slp_bool(1);
        }
    }
    return slp_bool(0);
}

static SlpVal slp_keys(SlpVal obj) {
    SlpVal l = slp_list();
    if (obj.kind == SLP_MAP) {
        SlpMap* m = obj.as.map;
        for (size_t i = 0; i < m->len; i++) slp_push(l, slp_str(m->keys[i]));
        SlpList* lst = l.as.list;
        for (size_t i = 0; i < lst->len; i++) {
            for (size_t j = i + 1; j < lst->len; j++) {
                if (strcmp(lst->items[i].as.str, lst->items[j].as.str) > 0) {
                    SlpVal tmp = lst->items[i];
                    lst->items[i] = lst->items[j];
                    lst->items[j] = tmp;
                }
            }
        }
    }
    return l;
}

static SlpVal slp_read_file(SlpVal path) {
    FILE* f = fopen(slp_to_cstr(path), "rb");
    if (!f) { fprintf(stderr, "Cannot read '%s'\n", slp_to_cstr(path)); exit(1); }
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    char* buf = (char*)malloc((size_t)sz + 1);
    size_t n = fread(buf, 1, (size_t)sz, f);
    buf[n] = '\0';
    fclose(f);
    SlpVal v; v.kind = SLP_STR; v.as.str = buf; return v;
}

static void slp_ensure_parent_dirs(const char* path) {
    char buf[1024];
    size_t n = strlen(path);
    if (n >= sizeof(buf)) return;
    memcpy(buf, path, n + 1);
    for (size_t i = 0; i < n; i++) {
        if (buf[i] == '/' || buf[i] == '\\') {
            if (i == 0 || (i == 2 && buf[1] == ':')) continue;
            char saved = buf[i];
            buf[i] = '\0';
#ifdef _WIN32
            CreateDirectoryA(buf, NULL);
#else
            mkdir(buf, 0755);
#endif
            buf[i] = saved;
        }
    }
}

static SlpVal slp_write_file(SlpVal path, SlpVal content) {
    const char* p = slp_to_cstr(path);
    slp_ensure_parent_dirs(p);
    FILE* f = fopen(p, "wb");
    if (!f) { fprintf(stderr, "Cannot write '%s'\n", p); exit(1); }
    const char* s = slp_to_cstr(content);
    fwrite(s, 1, strlen(s), f);
    fclose(f);
    return slp_null();
}

/* ---- Standard library parity: path, fs, json, str, units ---- */
static char* slp_dup_slash(const char* raw) {
    size_t n = strlen(raw);
    char* s = (char*)slp_alloc(n + 1);
    for (size_t i = 0; i < n; i++) s[i] = raw[i] == '\\' ? '/' : raw[i];
    s[n] = '\0';
    return s;
}

static SlpVal slp_path_normalize(SlpVal p) {
    char* norm = slp_dup_slash(slp_to_cstr(p));
    int is_abs = norm[0] == '/';
    SlpVal segs = slp_list();
    char* tok = norm;
    while (*tok) {
        while (*tok == '/') tok++;
        if (!*tok) break;
        char* end = tok;
        while (*end && *end != '/') end++;
        char saved = *end;
        *end = '\0';
        if (strcmp(tok, ".") == 0) {
        } else if (strcmp(tok, "..") == 0) {
            if (segs.as.list->len > 0 && strcmp(segs.as.list->items[segs.as.list->len - 1].as.str, "..") != 0) {
                segs.as.list->len--;
            } else if (!is_abs) {
                slp_push(segs, slp_str(".."));
            }
        } else {
            slp_push(segs, slp_str(tok));
        }
        *end = saved;
        tok = end;
    }
    if (segs.as.list->len == 0) return slp_str(is_abs ? "/" : ".");
    size_t cap = 64, pos = 0;
    char* out = (char*)slp_alloc(cap);
    if (is_abs) out[pos++] = '/';
    for (size_t i = 0; i < segs.as.list->len; i++) {
        const char* sg = segs.as.list->items[i].as.str;
        size_t sl = strlen(sg);
        size_t need = pos + sl + 2;
        if (need > cap) { while (cap < need) cap *= 2; out = (char*)slp_realloc(out, cap); }
        if (i > 0) out[pos++] = '/';
        memcpy(out + pos, sg, sl);
        pos += sl;
    }
    out[pos] = '\0';
    SlpVal v; v.kind = SLP_STR; v.as.str = out; return v;
}

static SlpVal slp_path_join(SlpVal parts) {
    if (parts.kind != SLP_LIST) return slp_throw(slp_str("path_join expects List"));
    int lead = 0;
    size_t cap = 64, pos = 0;
    char* out = (char*)slp_alloc(cap);
    int first_emitted = 0;
    for (size_t i = 0; i < parts.as.list->len; i++) {
        char* s = slp_dup_slash(slp_to_cstr(parts.as.list->items[i]));
        if (i == 0 && s[0] == '/') lead = 1;
        char* a = s;
        while (*a == '/') a++;
        size_t len = strlen(a);
        while (len > 0 && a[len - 1] == '/') { a[--len] = '\0'; }
        if (len == 0) continue;
        size_t need = pos + len + 3;
        if (need > cap) { while (cap < need) cap *= 2; out = (char*)slp_realloc(out, cap); }
        if (lead && !first_emitted) out[pos++] = '/';
        if (first_emitted) out[pos++] = '/';
        memcpy(out + pos, a, len);
        pos += len;
        first_emitted = 1;
    }
    out[pos] = '\0';
    SlpVal v; v.kind = SLP_STR; v.as.str = out; return v;
}

static SlpVal slp_path_dirname(SlpVal p) {
    char* s = slp_dup_slash(slp_to_cstr(p));
    int is_abs = s[0] == '/';
    size_t len = strlen(s);
    while (len > 0 && s[len - 1] == '/') s[--len] = '\0';
    if (len == 0) return slp_str(is_abs ? "/" : ".");
    char* slash = strrchr(s, '/');
    if (!slash) return slp_str(".");
    if (slash == s) return slp_str("/");
    *slash = '\0';
    return slp_str(s);
}

static SlpVal slp_path_basename(SlpVal p) {
    char* s = slp_dup_slash(slp_to_cstr(p));
    size_t len = strlen(s);
    while (len > 0 && s[len - 1] == '/') s[--len] = '\0';
    if (len == 0) return slp_str("");
    char* slash = strrchr(s, '/');
    return slp_str(slash ? slash + 1 : s);
}

static SlpVal slp_path_ext(SlpVal p) {
    SlpVal b = slp_path_basename(p);
    const char* s = b.as.str;
    const char* dot = strrchr(s, '.');
    if (!dot || dot == s) return slp_str("");
    return slp_str(dot + 1);
}

static SlpVal slp_fs_exists(SlpVal p) {
    const char* path = slp_to_cstr(p);
#ifdef _WIN32
    DWORD attr = GetFileAttributesA(path);
    return slp_bool(attr != INVALID_FILE_ATTRIBUTES);
#else
    struct stat st;
    return slp_bool(stat(path, &st) == 0);
#endif
}

static SlpVal slp_fs_mkdir_all(SlpVal p) {
    const char* path = slp_to_cstr(p);
    char buf[1024];
    size_t n = strlen(path);
    if (n >= sizeof(buf)) return slp_throw(slp_str("fs_mkdir_all: path too long"));
    memcpy(buf, path, n + 1);
    slp_ensure_parent_dirs(buf);
#ifdef _WIN32
    CreateDirectoryA(buf, NULL);
#else
    mkdir(buf, 0755);
#endif
    return slp_null();
}

static SlpVal slp_fs_read_text(SlpVal p) {
    const char* path = slp_to_cstr(p);
    FILE* f = fopen(path, "rb");
    if (!f) return slp_throw(slp_str("fs_read_text: cannot open file"));
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    char* buf = (char*)slp_alloc((size_t)sz + 1);
    size_t n = fread(buf, 1, (size_t)sz, f);
    buf[n] = '\0';
    fclose(f);
    SlpVal v; v.kind = SLP_STR; v.as.str = buf; return v;
}

static SlpVal slp_fs_write_text(SlpVal p, SlpVal s) {
    const char* path = slp_to_cstr(p);
    slp_ensure_parent_dirs(path);
    FILE* f = fopen(path, "wb");
    if (!f) return slp_throw(slp_str("fs_write_text: cannot write file"));
    const char* txt = slp_to_cstr(s);
    fwrite(txt, 1, strlen(txt), f);
    fclose(f);
    return slp_null();
}

static SlpVal slp_fs_list_dir(SlpVal p) {
    SlpVal out = slp_list();
    const char* dir = slp_to_cstr(p);
#ifdef _WIN32
    char pat[1024];
    snprintf(pat, sizeof(pat), "%s\\*", dir);
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pat, &fd);
    if (h == INVALID_HANDLE_VALUE) return slp_throw(slp_str("fs_list_dir: cannot open directory"));
    do {
        if (strcmp(fd.cFileName, ".") != 0 && strcmp(fd.cFileName, "..") != 0)
            slp_push(out, slp_str(fd.cFileName));
    } while (FindNextFileA(h, &fd));
    FindClose(h);
#endif
    SlpList* lst = out.as.list;
    for (size_t i = 0; i < lst->len; i++)
        for (size_t j = i + 1; j < lst->len; j++)
            if (strcmp(lst->items[i].as.str, lst->items[j].as.str) > 0) {
                SlpVal t = lst->items[i]; lst->items[i] = lst->items[j]; lst->items[j] = t;
            }
    return out;
}

static SlpVal slp_str_trim(SlpVal s) {
    const char* raw = slp_to_cstr(s);
    while (*raw == ' ' || *raw == '\t' || *raw == '\r' || *raw == '\n') raw++;
    size_t len = strlen(raw);
    while (len > 0 && (raw[len - 1] == ' ' || raw[len - 1] == '\t' || raw[len - 1] == '\r' || raw[len - 1] == '\n')) len--;
    char* out = (char*)slp_alloc(len + 1);
    memcpy(out, raw, len);
    out[len] = '\0';
    SlpVal v; v.kind = SLP_STR; v.as.str = out; return v;
}

static SlpVal slp_str_starts_with(SlpVal s, SlpVal pre) {
    const char* a = slp_to_cstr(s);
    const char* b = slp_to_cstr(pre);
    size_t bl = strlen(b);
    return slp_bool(strncmp(a, b, bl) == 0);
}

static SlpVal slp_str_ends_with(SlpVal s, SlpVal suf) {
    const char* a = slp_to_cstr(s);
    const char* b = slp_to_cstr(suf);
    size_t al = strlen(a), bl = strlen(b);
    if (bl > al) return slp_bool(0);
    return slp_bool(strcmp(a + (al - bl), b) == 0);
}

static SlpVal slp_str_contains(SlpVal s, SlpVal sub) {
    return slp_bool(strstr(slp_to_cstr(s), slp_to_cstr(sub)) != NULL);
}

static SlpVal slp_str_replace(SlpVal s, SlpVal old_s, SlpVal new_s) {
    const char* src = slp_to_cstr(s);
    const char* o = slp_to_cstr(old_s);
    const char* n = slp_to_cstr(new_s);
    size_t ol = strlen(o), nl = strlen(n);
    if (ol == 0) return slp_str(src);
    size_t cap = strlen(src) + 16, pos = 0;
    char* out = (char*)slp_alloc(cap);
    const char* cur = src;
    const char* hit;
    while ((hit = strstr(cur, o)) != NULL) {
        size_t chunk = (size_t)(hit - cur);
        size_t need = pos + chunk + nl + 1;
        if (need > cap) { while (cap < need) cap *= 2; out = (char*)slp_realloc(out, cap); }
        memcpy(out + pos, cur, chunk); pos += chunk;
        memcpy(out + pos, n, nl); pos += nl;
        cur = hit + ol;
    }
    size_t tail = strlen(cur);
    if (pos + tail + 1 > cap) out = (char*)slp_realloc(out, pos + tail + 1);
    memcpy(out + pos, cur, tail + 1);
    SlpVal v; v.kind = SLP_STR; v.as.str = out; return v;
}

static double slp_unit_factor(const char* u) {
    if (strcmp(u, "m") == 0) return 1.0;
    if (strcmp(u, "mm") == 0) return 0.001;
    if (strcmp(u, "cm") == 0) return 0.01;
    if (strcmp(u, "ft") == 0) return 0.3048;
    if (strcmp(u, "in") == 0) return 0.0254;
    return -1.0;
}

static SlpVal slp_unit_convert(SlpVal val, SlpVal from, SlpVal to) {
    double f = slp_unit_factor(slp_to_cstr(from));
    double t = slp_unit_factor(slp_to_cstr(to));
    if (f < 0.0 || t < 0.0) return slp_throw(slp_str("unit_convert: unknown unit"));
    return slp_num(val.as.num * f / t);
}

static SlpVal slp_unit_area_rect(SlpVal w, SlpVal d, SlpVal u) {
    double f = slp_unit_factor(slp_to_cstr(u));
    if (f < 0.0) return slp_throw(slp_str("unit_area_rect: unknown unit"));
    return slp_num((w.as.num * f) * (d.as.num * f));
}

static SlpVal slp_unit_volume_box(SlpVal w, SlpVal d, SlpVal h, SlpVal u) {
    double f = slp_unit_factor(slp_to_cstr(u));
    if (f < 0.0) return slp_throw(slp_str("unit_volume_box: unknown unit"));
    return slp_num((w.as.num * f) * (d.as.num * f) * (h.as.num * f));
}

static void slp_js_skip_ws(const char** p) {
    while (**p == ' ' || **p == '\t' || **p == '\r' || **p == '\n') (*p)++;
}

static SlpVal slp_js_parse_str(const char** p) {
    if (**p != '"') return slp_throw(slp_str("json_parse: expected string"));
    (*p)++;
    size_t cap = 32, pos = 0;
    char* out = (char*)slp_alloc(cap);
    while (**p && **p != '"') {
        char ch = *(*p)++;
        if (ch == '\\' && **p) {
            char e = *(*p)++;
            if (e == 'n') ch = '\n';
            else if (e == 'r') ch = '\r';
            else if (e == 't') ch = '\t';
            else ch = e;
        }
        if (pos + 2 > cap) { cap *= 2; out = (char*)slp_realloc(out, cap); }
        out[pos++] = ch;
    }
    if (**p != '"') return slp_throw(slp_str("json_parse: unterminated string"));
    (*p)++;
    out[pos] = '\0';
    SlpVal v; v.kind = SLP_STR; v.as.str = out; return v;
}

static SlpVal slp_js_parse_val(const char** p, int depth) {
    if (depth > 64) return slp_throw(slp_str("json_parse: max depth exceeded"));
    slp_js_skip_ws(p);
    if (**p == '"') return slp_js_parse_str(p);
    if (**p == '[') {
        (*p)++;
        SlpVal l = slp_list();
        slp_js_skip_ws(p);
        if (**p == ']') { (*p)++; return l; }
        while (**p) {
            slp_push(l, slp_js_parse_val(p, depth + 1));
            slp_js_skip_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == ']') { (*p)++; return l; }
            return slp_throw(slp_str("json_parse: expected ',' or ']'"));
        }
        return slp_throw(slp_str("json_parse: unterminated array"));
    }
    if (**p == '{') {
        (*p)++;
        SlpVal m = slp_map();
        slp_js_skip_ws(p);
        if (**p == '}') { (*p)++; return m; }
        while (**p) {
            slp_js_skip_ws(p);
            SlpVal k = slp_js_parse_str(p);
            slp_js_skip_ws(p);
            if (**p != ':') return slp_throw(slp_str("json_parse: expected ':'"));
            (*p)++;
            slp_set(m, k, slp_js_parse_val(p, depth + 1));
            slp_js_skip_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == '}') { (*p)++; return m; }
            return slp_throw(slp_str("json_parse: expected ',' or '}'"));
        }
        return slp_throw(slp_str("json_parse: unterminated object"));
    }
    if (strncmp(*p, "true", 4) == 0) { *p += 4; return slp_bool(1); }
    if (strncmp(*p, "false", 5) == 0) { *p += 5; return slp_bool(0); }
    if (strncmp(*p, "null", 4) == 0) { *p += 4; return slp_null(); }
    char* end = NULL;
    double d = strtod(*p, &end);
    if (end == *p) return slp_throw(slp_str("json_parse: unexpected token"));
    *p = end;
    return slp_num(d);
}

static SlpVal slp_json_parse(SlpVal s) {
    const char* p = slp_to_cstr(s);
    SlpVal res = slp_js_parse_val(&p, 0);
    slp_js_skip_ws(&p);
    if (*p != '\0') return slp_throw(slp_str("json_parse: trailing characters"));
    return res;
}

static void slp_js_buf_append(char** buf, size_t* pos, size_t* cap, const char* s) {
    size_t sl = strlen(s);
    if (*pos + sl + 2 > *cap) { while (*cap < *pos + sl + 2) *cap *= 2; *buf = (char*)slp_realloc(*buf, *cap); }
    memcpy(*buf + *pos, s, sl);
    *pos += sl;
    (*buf)[*pos] = '\0';
}

static void slp_js_emit(SlpVal v, char** buf, size_t* pos, size_t* cap, int depth) {
    if (depth > 64) { slp_throw(slp_str("json_stringify: max depth exceeded")); return; }
    if (v.kind == SLP_NULL) slp_js_buf_append(buf, pos, cap, "null");
    else if (v.kind == SLP_BOOL) slp_js_buf_append(buf, pos, cap, v.as.boolean ? "true" : "false");
    else if (v.kind == SLP_NUM) {
        if (!isfinite(v.as.num)) { slp_throw(slp_str("json_stringify: non-finite number")); return; }
        double norm = v.as.num == 0.0 ? 0.0 : v.as.num;
        char nb[64];
        if (fabs(norm - (double)(long long)norm) < 1e-9 && fabs(norm) < 1e15) snprintf(nb, sizeof(nb), "%lld", (long long)norm);
        else snprintf(nb, sizeof(nb), "%g", norm);
        slp_js_buf_append(buf, pos, cap, nb);
    } else if (v.kind == SLP_STR) {
        slp_js_buf_append(buf, pos, cap, "\"");
        for (const char* s = v.as.str; *s; s++) {
            if (*s == '"') slp_js_buf_append(buf, pos, cap, "\\\"");
            else if (*s == '\\') slp_js_buf_append(buf, pos, cap, "\\\\");
            else if (*s == '\n') slp_js_buf_append(buf, pos, cap, "\\n");
            else if (*s == '\r') slp_js_buf_append(buf, pos, cap, "\\r");
            else if (*s == '\t') slp_js_buf_append(buf, pos, cap, "\\t");
            else { char c[2] = { *s, '\0' }; slp_js_buf_append(buf, pos, cap, c); }
        }
        slp_js_buf_append(buf, pos, cap, "\"");
    } else if (v.kind == SLP_LIST) {
        slp_js_buf_append(buf, pos, cap, "[");
        for (size_t i = 0; i < v.as.list->len; i++) {
            if (i > 0) slp_js_buf_append(buf, pos, cap, ",");
            slp_js_emit(v.as.list->items[i], buf, pos, cap, depth + 1);
        }
        slp_js_buf_append(buf, pos, cap, "]");
    } else if (v.kind == SLP_MAP) {
        SlpVal ks = slp_keys(v);
        slp_js_buf_append(buf, pos, cap, "{");
        for (size_t i = 0; i < ks.as.list->len; i++) {
            if (i > 0) slp_js_buf_append(buf, pos, cap, ",");
            SlpVal k = ks.as.list->items[i];
            slp_js_emit(k, buf, pos, cap, depth + 1);
            slp_js_buf_append(buf, pos, cap, ":");
            slp_js_emit(slp_get(v, k), buf, pos, cap, depth + 1);
        }
        slp_js_buf_append(buf, pos, cap, "}");
    } else slp_js_buf_append(buf, pos, cap, "null");
}

static SlpVal slp_json_stringify(SlpVal v) {
    size_t cap = 64, pos = 0;
    char* buf = (char*)slp_alloc(cap);
    buf[0] = '\0';
    slp_js_emit(v, &buf, &pos, &cap, 0);
    SlpVal r; r.kind = SLP_STR; r.as.str = buf; return r;
}

static SlpVal slp_cli_args(void) {
    SlpVal l = slp_list();
    for (int i = 1; i < g_slp_argc; i++) slp_push(l, slp_str(g_slp_argv[i]));
    return l;
}

static SlpVal slp_exit_fn(SlpVal code) {
    slp_arena_free_all();
    exit(code.kind == SLP_NUM ? (int)code.as.num : 0);
    return slp_null();
}

static SlpVal slp_sqrt(SlpVal v) { return slp_num(sqrt(v.as.num)); }
static SlpVal slp_sin(SlpVal v)  { return slp_num(sin(v.as.num)); }
static SlpVal slp_cos(SlpVal v)  { return slp_num(cos(v.as.num)); }
static SlpVal slp_abs(SlpVal v)  { return slp_num(fabs(v.as.num)); }
static SlpVal slp_round(SlpVal v){ return slp_num(round(v.as.num)); }
static SlpVal slp_min(SlpVal a, SlpVal b) { return slp_num(a.as.num < b.as.num ? a.as.num : b.as.num); }
static SlpVal slp_max(SlpVal a, SlpVal b) { return slp_num(a.as.num > b.as.num ? a.as.num : b.as.num); }

/* ---- Raw pointers ---- */
static SlpVal slp_ptr_alloc(SlpVal n) {
    size_t sz = n.kind == SLP_NUM && n.as.num > 0 ? (size_t)n.as.num : 1;
    return slp_ptr(calloc(1, sz));
}
static SlpVal slp_ptr_free(SlpVal p) {
    if (p.kind == SLP_PTR && p.as.ptr) free(p.as.ptr);
    return slp_null();
}
static SlpVal slp_ptr_read_u8(SlpVal p, SlpVal off) {
    if (p.kind != SLP_PTR || !p.as.ptr) return slp_num(0);
    return slp_num((double)((unsigned char*)p.as.ptr)[(size_t)off.as.num]);
}
static SlpVal slp_ptr_write_u8(SlpVal p, SlpVal off, SlpVal val) {
    if (p.kind == SLP_PTR && p.as.ptr) {
        ((unsigned char*)p.as.ptr)[(size_t)off.as.num] = (unsigned char)val.as.num;
    }
    return slp_null();
}
static SlpVal slp_ptr_read_f64(SlpVal p, SlpVal off) {
    if (p.kind != SLP_PTR || !p.as.ptr) return slp_num(0);
    double d = 0.0;
    memcpy(&d, (unsigned char*)p.as.ptr + (size_t)off.as.num, sizeof(double));
    return slp_num(d);
}
static SlpVal slp_ptr_write_f64(SlpVal p, SlpVal off, SlpVal val) {
    if (p.kind == SLP_PTR && p.as.ptr) {
        double d = val.as.num;
        memcpy((unsigned char*)p.as.ptr + (size_t)off.as.num, &d, sizeof(double));
    }
    return slp_null();
}

/* ---- Extra stdlib helpers ---- */
static SlpVal slp_range(SlpVal n) {
    SlpVal l = slp_list();
    long long end = n.kind == SLP_NUM ? (long long)n.as.num : 0;
    for (long long i = 0; i < end; i++) slp_push(l, slp_num((double)i));
    return l;
}

static SlpVal slp_map_fn(SlpVal l, SlpVal (*f)(SlpVal)) {
    SlpVal out = slp_list();
    if (l.kind == SLP_LIST) {
        for (size_t i = 0; i < l.as.list->len; i++) slp_push(out, f(l.as.list->items[i]));
    }
    return out;
}

static SlpVal slp_filter_fn(SlpVal l, SlpVal (*f)(SlpVal)) {
    SlpVal out = slp_list();
    if (l.kind == SLP_LIST) {
        for (size_t i = 0; i < l.as.list->len; i++) {
            SlpVal item = l.as.list->items[i];
            if (slp_truthy(f(item))) slp_push(out, item);
        }
    }
    return out;
}

static SlpVal slp_reduce_fn(SlpVal l, SlpVal init, SlpVal (*f)(SlpVal, SlpVal)) {
    SlpVal acc = init;
    if (l.kind == SLP_LIST) {
        for (size_t i = 0; i < l.as.list->len; i++) acc = f(acc, l.as.list->items[i]);
    }
    return acc;
}

static SlpVal slp_map_val(SlpVal l, SlpVal f) {
    SlpVal out = slp_list();
    if (l.kind == SLP_LIST) {
        for (size_t i = 0; i < l.as.list->len; i++)
            slp_push(out, slp_call_closure_n(f, 1, l.as.list->items[i]));
    }
    return out;
}

static SlpVal slp_filter_val(SlpVal l, SlpVal f) {
    SlpVal out = slp_list();
    if (l.kind == SLP_LIST) {
        for (size_t i = 0; i < l.as.list->len; i++) {
            SlpVal item = l.as.list->items[i];
            if (slp_truthy(slp_call_closure_n(f, 1, item))) slp_push(out, item);
        }
    }
    return out;
}

static SlpVal slp_reduce_val(SlpVal l, SlpVal init, SlpVal f) {
    SlpVal acc = init;
    if (l.kind == SLP_LIST) {
        for (size_t i = 0; i < l.as.list->len; i++)
            acc = slp_call_closure_n(f, 2, acc, l.as.list->items[i]);
    }
    return acc;
}

static SlpVal slp_pop(SlpVal l) {
    if (l.kind == SLP_LIST && l.as.list->len > 0) {
        l.as.list->len--;
        return l.as.list->items[l.as.list->len];
    }
    return slp_null();
}

static SlpVal slp_join_str(SlpVal l, SlpVal sep) {
    if (l.kind != SLP_LIST) return slp_str("");
    const char* s = slp_to_cstr(sep);
    size_t sl = strlen(s), cap = 64, pos = 0;
    char* buf = (char*)slp_alloc(cap);
    for (size_t i = 0; i < l.as.list->len; i++) {
        const char* p = slp_to_cstr(l.as.list->items[i]);
        size_t pl = strlen(p);
        size_t need = pos + pl + (i ? sl : 0) + 1;
        if (need > cap) {
            while (cap < need) cap *= 2;
            char* nb = (char*)slp_alloc(cap);
            memcpy(nb, buf, pos);
            buf = nb;
        }
        if (i) { memcpy(buf + pos, s, sl); pos += sl; }
        memcpy(buf + pos, p, pl);
        pos += pl;
    }
    buf[pos] = '\0';
    SlpVal v; v.kind = SLP_STR; v.as.str = buf; return v;
}

static SlpVal slp_split_str(SlpVal str, SlpVal delim) {
    SlpVal l = slp_list();
    const char* s = slp_to_cstr(str);
    const char* d = slp_to_cstr(delim);
    size_t dl = strlen(d);
    if (dl == 0) { slp_push(l, slp_str(s)); return l; }
    const char* cur = s;
    const char* hit;
    while ((hit = strstr(cur, d)) != NULL) {
        size_t n = (size_t)(hit - cur);
        char* part = (char*)slp_alloc(n + 1);
        memcpy(part, cur, n);
        part[n] = '\0';
        SlpVal pv; pv.kind = SLP_STR; pv.as.str = part;
        slp_push(l, pv);
        cur = hit + dl;
    }
    slp_push(l, slp_str(cur));
    return l;
}

#ifdef _WIN32
/* ---- Win32 Threads / Channels / Mutexes ---- */
typedef struct {
    HANDLE thread;
    SlpVal (*fn)(SlpVal);
    SlpVal arg;
    SlpVal result;
} SlpTask;

static DWORD WINAPI slp_thread_tramp(LPVOID p) {
    SlpTask* t = (SlpTask*)p;
    t->result = t->fn(t->arg);
    return 0;
}

static SlpVal slp_spawn_fn(SlpVal (*fn)(SlpVal), SlpVal arg) {
    SlpTask* t = (SlpTask*)calloc(1, sizeof(SlpTask));
    t->fn = fn;
    t->arg = arg;
    t->result = slp_null();
    t->thread = CreateThread(NULL, 0, slp_thread_tramp, t, 0, NULL);
    return slp_ptr(t);
}

static SlpVal slp_join_task(SlpVal task) {
    if (task.kind != SLP_PTR || !task.as.ptr) return slp_null();
    SlpTask* t = (SlpTask*)task.as.ptr;
    if (t->thread) {
        WaitForSingleObject(t->thread, INFINITE);
        CloseHandle(t->thread);
        t->thread = NULL;
    }
    SlpVal r = t->result;
    free(t);
    return r;
}

typedef struct SlpChanNode {
    SlpVal val;
    struct SlpChanNode* next;
} SlpChanNode;

typedef struct {
    CRITICAL_SECTION cs;
    CONDITION_VARIABLE cv;
    SlpChanNode* head;
    SlpChanNode* tail;
} SlpChan;

static SlpVal slp_chan_new(void) {
    SlpChan* c = (SlpChan*)calloc(1, sizeof(SlpChan));
    InitializeCriticalSection(&c->cs);
    InitializeConditionVariable(&c->cv);
    return slp_ptr(c);
}

static SlpVal slp_chan_send(SlpVal ch, SlpVal v) {
    if (ch.kind != SLP_PTR || !ch.as.ptr) return slp_null();
    SlpChan* c = (SlpChan*)ch.as.ptr;
    SlpChanNode* node = (SlpChanNode*)malloc(sizeof(SlpChanNode));
    node->val = v;
    node->next = NULL;
    EnterCriticalSection(&c->cs);
    if (c->tail) c->tail->next = node; else c->head = node;
    c->tail = node;
    WakeConditionVariable(&c->cv);
    LeaveCriticalSection(&c->cs);
    return slp_null();
}

static SlpVal slp_chan_recv(SlpVal ch) {
    if (ch.kind != SLP_PTR || !ch.as.ptr) return slp_null();
    SlpChan* c = (SlpChan*)ch.as.ptr;
    EnterCriticalSection(&c->cs);
    while (!c->head) SleepConditionVariableCS(&c->cv, &c->cs, INFINITE);
    SlpChanNode* node = c->head;
    c->head = node->next;
    if (!c->head) c->tail = NULL;
    LeaveCriticalSection(&c->cs);
    SlpVal v = node->val;
    free(node);
    return v;
}

static SlpVal slp_mutex_new(void) {
    CRITICAL_SECTION* cs = (CRITICAL_SECTION*)calloc(1, sizeof(CRITICAL_SECTION));
    InitializeCriticalSection(cs);
    return slp_ptr(cs);
}
static SlpVal slp_mutex_lock(SlpVal m) {
    if (m.kind == SLP_PTR && m.as.ptr) EnterCriticalSection((CRITICAL_SECTION*)m.as.ptr);
    return slp_null();
}
static SlpVal slp_mutex_unlock(SlpVal m) {
    if (m.kind == SLP_PTR && m.as.ptr) LeaveCriticalSection((CRITICAL_SECTION*)m.as.ptr);
    return slp_null();
}

/* ---- WinHTTP HTTPS ---- */
static SlpVal slp_http_req(const char* method, const char* url, const char* body) {
    int is_https = (strncmp(url, "https://", 8) == 0);
    const char* rest = is_https ? url + 8 : (strncmp(url, "http://", 7) == 0 ? url + 7 : url);
    const char* slash = strchr(rest, '/');
    char host_buf[256] = {0};
    const char* path = slash ? slash : "/";
    size_t hlen = slash ? (size_t)(slash - rest) : strlen(rest);
    if (hlen >= sizeof(host_buf)) hlen = sizeof(host_buf) - 1;
    memcpy(host_buf, rest, hlen);
    INTERNET_PORT port = is_https ? INTERNET_DEFAULT_HTTPS_PORT : INTERNET_DEFAULT_HTTP_PORT;
    char* colon = strchr(host_buf, ':');
    if (colon) { *colon = '\0'; port = (INTERNET_PORT)atoi(colon + 1); }

    wchar_t w_host[256], w_path[1024], w_meth[16];
    MultiByteToWideChar(CP_UTF8, 0, host_buf, -1, w_host, 256);
    MultiByteToWideChar(CP_UTF8, 0, path, -1, w_path, 1024);
    MultiByteToWideChar(CP_UTF8, 0, method, -1, w_meth, 16);

    HINTERNET hs = WinHttpOpen(L"ShilpC/1.0", WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, NULL, NULL, 0);
    if (!hs) return slp_throw(slp_str("WinHttpOpen failed"));
    HINTERNET hc = WinHttpConnect(hs, w_host, port, 0);
    if (!hc) { WinHttpCloseHandle(hs); return slp_throw(slp_str("WinHttpConnect failed")); }
    DWORD flags = is_https ? WINHTTP_FLAG_SECURE : 0;
    HINTERNET hr = WinHttpOpenRequest(hc, w_meth, w_path, NULL, NULL, NULL, flags);
    if (!hr) { WinHttpCloseHandle(hc); WinHttpCloseHandle(hs); return slp_throw(slp_str("WinHttpOpenRequest failed")); }
    DWORD blen = body ? (DWORD)strlen(body) : 0;
    BOOL ok = WinHttpSendRequest(hr, WINHTTP_NO_ADDITIONAL_HEADERS, 0, (LPVOID)body, blen, blen, 0)
           && WinHttpReceiveResponse(hr, NULL);
    if (!ok) { WinHttpCloseHandle(hr); WinHttpCloseHandle(hc); WinHttpCloseHandle(hs); return slp_throw(slp_str("HTTP request failed")); }

    size_t cap = 4096, len = 0;
    char* out = (char*)malloc(cap);
    DWORD avail = 0;
    while (WinHttpQueryDataAvailable(hr, &avail) && avail > 0) {
        if (len + avail + 1 > cap) {
            while (cap < len + avail + 1) cap *= 2;
            out = (char*)realloc(out, cap);
        }
        DWORD read_n = 0;
        WinHttpReadData(hr, out + len, avail, &read_n);
        len += read_n;
    }
    out[len] = '\0';
    WinHttpCloseHandle(hr); WinHttpCloseHandle(hc); WinHttpCloseHandle(hs);
    SlpVal r = slp_str(out);
    free(out);
    return r;
}
static SlpVal slp_http_get(SlpVal url) { return slp_http_req("GET", slp_to_cstr(url), NULL); }
static SlpVal slp_http_post(SlpVal url, SlpVal body) { return slp_http_req("POST", slp_to_cstr(url), slp_to_cstr(body)); }

/* ---- BCrypt SHA-256 ---- */
static SlpVal slp_sha256(SlpVal data) {
    const char* s = slp_to_cstr(data);
    BCRYPT_ALG_HANDLE alg = NULL;
    BCRYPT_HASH_HANDLE hash = NULL;
    unsigned char digest[32] = {0};
    if (BCryptOpenAlgorithmProvider(&alg, BCRYPT_SHA256_ALGORITHM, NULL, 0) == 0) {
        if (BCryptCreateHash(alg, &hash, NULL, 0, NULL, 0, 0) == 0) {
            BCryptHashData(hash, (PUCHAR)s, (ULONG)strlen(s), 0);
            BCryptFinishHash(hash, digest, 32, 0);
            BCryptDestroyHash(hash);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
    }
    char hex[65];
    static const char* d = "0123456789abcdef";
    for (int i = 0; i < 32; i++) { hex[i * 2] = d[digest[i] >> 4]; hex[i * 2 + 1] = d[digest[i] & 15]; }
    hex[64] = '\0';
    return slp_str(hex);
}

/* ---- Dynamic DLL FFI ---- */
static SlpVal slp_ffi_open(SlpVal path) {
    HMODULE m = LoadLibraryA(slp_to_cstr(path));
    if (!m) return slp_throw(slp_str("LoadLibraryA failed"));
    return slp_ptr((void*)m);
}
static SlpVal slp_ffi_call1_num(SlpVal lib, SlpVal sym, SlpVal a0) {
    if (lib.kind != SLP_PTR || !lib.as.ptr) return slp_num(0);
    typedef double (*fn1)(double);
    fn1 f = (fn1)GetProcAddress((HMODULE)lib.as.ptr, slp_to_cstr(sym));
    if (!f) return slp_throw(slp_str("GetProcAddress failed"));
    return slp_num(f(a0.as.num));
}
static SlpVal slp_ffi_call2_num(SlpVal lib, SlpVal sym, SlpVal a0, SlpVal a1) {
    if (lib.kind != SLP_PTR || !lib.as.ptr) return slp_num(0);
    typedef double (*fn2)(double, double);
    fn2 f = (fn2)GetProcAddress((HMODULE)lib.as.ptr, slp_to_cstr(sym));
    if (!f) return slp_throw(slp_str("GetProcAddress failed"));
    return slp_num(f(a0.as.num, a1.as.num));
}

/* ---- Win32 2D Window + StretchDIBits ---- */
typedef struct {
    HWND hwnd;
    int w, h;
    unsigned int* pixels;
    int closed;
} SlpWin;

static LRESULT CALLBACK slp_wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_CLOSE || msg == WM_DESTROY) {
        SlpWin* w = (SlpWin*)GetWindowLongPtrA(hwnd, GWLP_USERDATA);
        if (w) w->closed = 1;
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static unsigned int slp_hex_col(const char* h) {
    if (*h == '#') h++;
    return (unsigned int)strtoul(h, NULL, 16);
}

static SlpVal slp_win_open(SlpVal title, SlpVal w, SlpVal h) {
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = slp_wnd_proc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "ShilpCWin";
    RegisterClassA(&wc);
    int wi = (int)w.as.num, hi = (int)h.as.num;
    SlpWin* win = (SlpWin*)calloc(1, sizeof(SlpWin));
    win->w = wi; win->h = hi;
    win->pixels = (unsigned int*)calloc((size_t)(wi * hi), sizeof(unsigned int));
    win->hwnd = CreateWindowExA(0, "ShilpCWin", slp_to_cstr(title),
        WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, wi, hi, NULL, NULL, wc.hInstance, NULL);
    SetWindowLongPtrA(win->hwnd, GWLP_USERDATA, (LONG_PTR)win);
    return slp_ptr(win);
}

static SlpVal slp_win_poll(SlpVal winv) {
    if (winv.kind != SLP_PTR || !winv.as.ptr) return slp_bool(0);
    SlpWin* win = (SlpWin*)winv.as.ptr;
    MSG msg;
    while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageA(&msg);
    }
    return slp_bool(!win->closed);
}

static SlpVal slp_win_clear(SlpVal winv, SlpVal hex) {
    SlpWin* win = (SlpWin*)winv.as.ptr;
    unsigned int c = slp_hex_col(slp_to_cstr(hex));
    for (int i = 0; i < win->w * win->h; i++) win->pixels[i] = c;
    return slp_null();
}

static SlpVal slp_win_rect(SlpVal winv, SlpVal xv, SlpVal yv, SlpVal wv, SlpVal hv, SlpVal hex) {
    SlpWin* win = (SlpWin*)winv.as.ptr;
    unsigned int c = slp_hex_col(slp_to_cstr(hex));
    int x0 = (int)xv.as.num, y0 = (int)yv.as.num;
    int x1 = x0 + (int)wv.as.num, y1 = y0 + (int)hv.as.num;
    for (int y = y0; y < y1; y++) {
        if (y < 0 || y >= win->h) continue;
        for (int x = x0; x < x1; x++) {
            if (x < 0 || x >= win->w) continue;
            win->pixels[y * win->w + x] = c;
        }
    }
    return slp_null();
}

static SlpVal slp_win_present(SlpVal winv) {
    SlpWin* win = (SlpWin*)winv.as.ptr;
    HDC hdc = GetDC(win->hwnd);
    BITMAPINFO bi;
    memset(&bi, 0, sizeof(bi));
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = win->w;
    bi.bmiHeader.biHeight = -win->h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    StretchDIBits(hdc, 0, 0, win->w, win->h, 0, 0, win->w, win->h, win->pixels, &bi, DIB_RGB_COLORS, SRCCOPY);
    ReleaseDC(win->hwnd, hdc);
    return slp_null();
}

/* ---- Direct3D 11 DirectCompute (cs_5_0) ---- */
static ID3D11Device* g_slp_d3d_dev = NULL;
static ID3D11DeviceContext* g_slp_d3d_ctx = NULL;

static int slp_d3d_init(void) {
    if (g_slp_d3d_dev) return 1;
    D3D_FEATURE_LEVEL fl = D3D_FEATURE_LEVEL_11_0;
    HRESULT hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, &fl, 1,
        D3D11_SDK_VERSION, &g_slp_d3d_dev, NULL, &g_slp_d3d_ctx);
    return SUCCEEDED(hr);
}

typedef struct {
    ID3D11Buffer* buf;
    ID3D11UnorderedAccessView* uav;
    size_t len;
} SlpGpuBuf;

static SlpVal slp_gpu_compile(SlpVal hlsl, SlpVal entry) {
    if (!slp_d3d_init()) return slp_throw(slp_str("D3D11CreateDevice failed"));
    const char* src = slp_to_cstr(hlsl);
    const char* ent = slp_to_cstr(entry);
    ID3DBlob* blob = NULL;
    ID3DBlob* err = NULL;
    HRESULT hr = D3DCompile(src, strlen(src), NULL, NULL, NULL, ent, "cs_5_0", 0, 0, &blob, &err);
    if (FAILED(hr)) {
        if (err) err->lpVtbl->Release(err);
        return slp_throw(slp_str("D3DCompile failed"));
    }
    ID3D11ComputeShader* cs = NULL;
    hr = g_slp_d3d_dev->lpVtbl->CreateComputeShader(g_slp_d3d_dev,
        blob->lpVtbl->GetBufferPointer(blob), blob->lpVtbl->GetBufferSize(blob), NULL, &cs);
    blob->lpVtbl->Release(blob);
    if (FAILED(hr)) return slp_throw(slp_str("CreateComputeShader failed"));
    return slp_ptr(cs);
}

static SlpVal slp_gpu_buffer(SlpVal init_v) {
    if (!slp_d3d_init()) return slp_throw(slp_str("D3D11CreateDevice failed"));
    size_t len = init_v.kind == SLP_LIST ? init_v.as.list->len : (size_t)init_v.as.num;
    float* data = (float*)calloc(len ? len : 1, sizeof(float));
    if (init_v.kind == SLP_LIST) {
        for (size_t i = 0; i < len; i++) data[i] = (float)init_v.as.list->items[i].as.num;
    }
    D3D11_BUFFER_DESC desc = {0};
    desc.ByteWidth = (UINT)(len * sizeof(float));
    desc.Usage = D3D11_USAGE_DEFAULT;
    desc.BindFlags = D3D11_BIND_UNORDERED_ACCESS;
    desc.MiscFlags = D3D11_RESOURCE_MISC_BUFFER_STRUCTURED;
    desc.StructureByteStride = sizeof(float);
    D3D11_SUBRESOURCE_DATA sd = {0};
    sd.pSysMem = data;
    SlpGpuBuf* gb = (SlpGpuBuf*)calloc(1, sizeof(SlpGpuBuf));
    gb->len = len;
    HRESULT hr = g_slp_d3d_dev->lpVtbl->CreateBuffer(g_slp_d3d_dev, &desc, init_v.kind == SLP_LIST ? &sd : NULL, &gb->buf);
    free(data);
    if (FAILED(hr)) { free(gb); return slp_throw(slp_str("CreateBuffer failed")); }
    D3D11_UNORDERED_ACCESS_VIEW_DESC ud = {0};
    ud.Format = DXGI_FORMAT_UNKNOWN;
    ud.ViewDimension = D3D11_UAV_DIMENSION_BUFFER;
    ud.Buffer.NumElements = (UINT)len;
    hr = g_slp_d3d_dev->lpVtbl->CreateUnorderedAccessView(g_slp_d3d_dev, (ID3D11Resource*)gb->buf, &ud, &gb->uav);
    if (FAILED(hr)) return slp_throw(slp_str("CreateUAV failed"));
    return slp_ptr(gb);
}

static SlpVal slp_gpu_dispatch(SlpVal shv, SlpVal bufs, SlpVal gxv, SlpVal gyv, SlpVal gzv) {
    ID3D11ComputeShader* cs = (ID3D11ComputeShader*)shv.as.ptr;
    UINT n = (UINT)(bufs.kind == SLP_LIST ? bufs.as.list->len : 0);
    ID3D11UnorderedAccessView* uavs[16] = {0};
    ID3D11UnorderedAccessView* nulls[16] = {0};
    if (n > 16) n = 16;
    for (UINT i = 0; i < n; i++) uavs[i] = ((SlpGpuBuf*)bufs.as.list->items[i].as.ptr)->uav;
    g_slp_d3d_ctx->lpVtbl->CSSetShader(g_slp_d3d_ctx, cs, NULL, 0);
    g_slp_d3d_ctx->lpVtbl->CSSetUnorderedAccessViews(g_slp_d3d_ctx, 0, n, uavs, NULL);
    g_slp_d3d_ctx->lpVtbl->Dispatch(g_slp_d3d_ctx, (UINT)gxv.as.num, (UINT)gyv.as.num, (UINT)gzv.as.num);
    g_slp_d3d_ctx->lpVtbl->CSSetUnorderedAccessViews(g_slp_d3d_ctx, 0, n, nulls, NULL);
    return slp_null();
}

static SlpVal slp_gpu_read(SlpVal bv) {
    SlpGpuBuf* gb = (SlpGpuBuf*)bv.as.ptr;
    D3D11_BUFFER_DESC desc = {0};
    desc.ByteWidth = (UINT)(gb->len * sizeof(float));
    desc.Usage = D3D11_USAGE_STAGING;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ID3D11Buffer* stg = NULL;
    HRESULT hr = g_slp_d3d_dev->lpVtbl->CreateBuffer(g_slp_d3d_dev, &desc, NULL, &stg);
    if (FAILED(hr) || !stg) return slp_throw(slp_str("GPU staging CreateBuffer failed"));
    g_slp_d3d_ctx->lpVtbl->CopyResource(g_slp_d3d_ctx, (ID3D11Resource*)stg, (ID3D11Resource*)gb->buf);
    D3D11_MAPPED_SUBRESOURCE ms = {0};
    hr = g_slp_d3d_ctx->lpVtbl->Map(g_slp_d3d_ctx, (ID3D11Resource*)stg, 0, D3D11_MAP_READ, 0, &ms);
    if (FAILED(hr) || !ms.pData) {
        stg->lpVtbl->Release(stg);
        return slp_throw(slp_str("GPU Map failed"));
    }
    SlpVal out = slp_list();
    float* p = (float*)ms.pData;
    for (size_t i = 0; i < gb->len; i++) slp_push(out, slp_num((double)p[i]));
    g_slp_d3d_ctx->lpVtbl->Unmap(g_slp_d3d_ctx, (ID3D11Resource*)stg, 0);
    stg->lpVtbl->Release(stg);
    return out;
}
#else
/* Non-Windows explicit runtime error stubs (Shilp native Win32 backend requires Windows/MSVC) */
static SlpVal slp_http_get(SlpVal u) { (void)u; return slp_throw(slp_str("http_get requires Windows WinHTTP backend")); }
static SlpVal slp_http_post(SlpVal u, SlpVal b) { (void)u; (void)b; return slp_throw(slp_str("http_post requires Windows WinHTTP backend")); }
static SlpVal slp_sha256(SlpVal d) { (void)d; return slp_throw(slp_str("sha256 requires Windows BCrypt backend")); }
static SlpVal slp_chan_new(void) { return slp_throw(slp_str("chan requires Windows backend")); }
static SlpVal slp_chan_send(SlpVal c, SlpVal v) { (void)c; (void)v; return slp_throw(slp_str("chan_send requires Windows backend")); }
static SlpVal slp_chan_recv(SlpVal c) { (void)c; return slp_throw(slp_str("chan_recv requires Windows backend")); }
static SlpVal slp_mutex_new(void) { return slp_throw(slp_str("mutex requires Windows backend")); }
static SlpVal slp_mutex_lock(SlpVal m) { (void)m; return slp_throw(slp_str("mutex_lock requires Windows backend")); }
static SlpVal slp_mutex_unlock(SlpVal m) { (void)m; return slp_throw(slp_str("mutex_unlock requires Windows backend")); }
static SlpVal slp_spawn_fn(SlpVal (*f)(SlpVal), SlpVal a) { (void)f; (void)a; return slp_throw(slp_str("spawn requires Windows backend")); }
static SlpVal slp_join_task(SlpVal t) { (void)t; return slp_throw(slp_str("join requires Windows backend")); }
static SlpVal slp_ffi_open(SlpVal p) { (void)p; return slp_throw(slp_str("ffi_open requires Windows backend")); }
static SlpVal slp_ffi_call1_num(SlpVal l, SlpVal s, SlpVal a) { (void)l; (void)s; (void)a; return slp_throw(slp_str("ffi_call1 requires Windows backend")); }
static SlpVal slp_ffi_call2_num(SlpVal l, SlpVal s, SlpVal a, SlpVal b) { (void)l; (void)s; (void)a; (void)b; return slp_throw(slp_str("ffi_call2 requires Windows backend")); }
static SlpVal slp_win_open(SlpVal t, SlpVal w, SlpVal h) { (void)t; (void)w; (void)h; return slp_throw(slp_str("win_open requires Windows backend")); }
static SlpVal slp_win_poll(SlpVal w) { (void)w; return slp_bool(0); }
static SlpVal slp_win_clear(SlpVal w, SlpVal c) { (void)w; (void)c; return slp_null(); }
static SlpVal slp_win_rect(SlpVal w, SlpVal x, SlpVal y, SlpVal ww, SlpVal h, SlpVal c) { (void)w; (void)x; (void)y; (void)ww; (void)h; (void)c; return slp_null(); }
static SlpVal slp_win_present(SlpVal w) { (void)w; return slp_null(); }
static SlpVal slp_gpu_compile(SlpVal s, SlpVal e) { (void)s; (void)e; return slp_throw(slp_str("gpu_compile requires Windows D3D11 backend")); }
static SlpVal slp_gpu_buffer(SlpVal i) { (void)i; return slp_throw(slp_str("gpu_buffer requires Windows D3D11 backend")); }
static SlpVal slp_gpu_dispatch(SlpVal s, SlpVal b, SlpVal x, SlpVal y, SlpVal z) { (void)s; (void)b; (void)x; (void)y; (void)z; return slp_throw(slp_str("gpu_dispatch requires Windows D3D11 backend")); }
static SlpVal slp_gpu_read(SlpVal b) { (void)b; return slp_throw(slp_str("gpu_read requires Windows D3D11 backend")); }
#endif

#endif
