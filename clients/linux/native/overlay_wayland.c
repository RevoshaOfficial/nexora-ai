/*
 * Freefall Native Wayland Layer-Shell Overlay for Fedora KDE Plasma 6 (KWin).
 *
 * Renders a fullscreen transparent click-through overlay on `zwlr_layer_shell_v1`
 * (LAYER_OVERLAY) using Wayland SHM + Cairo + PangoCairo:
 * - Animated Companion orb gliding smoothly to target coordinates with live mic rings
 * - Floating status pill (Listening / Thinking / Working / Waiting / Live)
 * - Full Guide-mode draw shapes (box, highlight, circle, ellipse, line, arrow, stroke,
 *   pen, marker, step badge, label, card, text, answer card)
 * - Interactive Confirmation Pill (Allow / Deny + countdown bar) using dynamic wl_region
 *   input masking so ONLY the active pill accepts pointer clicks while the rest of the
 *   screen stays 100% click-through!
 */
#define _GNU_SOURCE
#include <cairo.h>
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <pango/pangocairo.h>
#include <poll.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>

#include "wlr-layer-shell-client-protocol.h"

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

/* Click action callbacks delivered to Rust */
typedef void (*ff_overlay_click_cb)(int action, const char *id, void *userdata);
/* Actions: 1 = confirm allow, 2 = confirm deny, 3 = dismiss answer */

typedef struct {
    int shape;      /* 0=point, 1=box, 2=highlight, 3=circle, 4=ellipse, 5=line, 6=arrow, 7=stroke/pen, 8=marker, 9=step, 10=label, 11=card, 12=text, 13=answer */
    double *pts;    /* flat x0, y0, x1, y1, ... */
    int n_pts;
    double w, h;
    int step;
    char *text;
    double r, g, b, a;
    double width;
    bool straight;
} ff_draw_item;

typedef struct {
    bool visible;
    double target_x, target_y;
    double cur_x, cur_y;
    bool has_pos;
    double audio_level;
    bool listening;
    char status[64];
    char detail[160];

    bool has_confirm;
    char confirm_id[128];
    char confirm_summary[256];
    double confirm_fraction; /* 1.0 -> 0.0 */

    bool has_answer;
    char answer_text[4096];

    ff_draw_item *items;
    int n_items;
} ff_overlay_state;

typedef struct {
    struct wl_display *display;
    struct wl_registry *registry;
    struct wl_compositor *compositor;
    struct wl_shm *shm;
    struct wl_seat *seat;
    struct wl_pointer *pointer;
    struct zwlr_layer_shell_v1 *layer_shell;

    struct wl_surface *surface;
    struct zwlr_layer_surface_v1 *layer_surface;

    int width, height;
    bool configured;
    bool running;
    int wake_pipe[2];

    /* Pointer tracking for clickable pills */
    double ptr_x, ptr_y;
    /* Active clickable rects: [x, y, w, h] */
    double allow_rect[4];
    double deny_rect[4];
    double answer_close_rect[4];
    bool has_input_region;

    /* Reusable SHM buffer */
    struct wl_buffer *buffer;
    uint8_t *shm_data;
    size_t shm_size;
    int buf_w, buf_h;

    pthread_mutex_t mu;
    ff_overlay_state st;
    ff_overlay_click_cb on_click;
    void *userdata;
    pthread_t thread;
} ff_overlay;

static double now_sec(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec * 1e-9;
}

static void free_items(ff_draw_item *items, int n) {
    if (!items) return;
    for (int i = 0; i < n; i++) {
        free(items[i].pts);
        free(items[i].text);
    }
    free(items);
}

static void rounded_rect(cairo_t *cr, double x, double y, double w, double h, double r) {
    if (r > w * 0.5) r = w * 0.5;
    if (r > h * 0.5) r = h * 0.5;
    cairo_new_sub_path(cr);
    cairo_arc(cr, x + w - r, y + r, r, -M_PI / 2.0, 0);
    cairo_arc(cr, x + w - r, y + h - r, r, 0, M_PI / 2.0);
    cairo_arc(cr, x + r, y + h - r, r, M_PI / 2.0, M_PI);
    cairo_arc(cr, x + r, y + r, r, M_PI, 3.0 * M_PI / 2.0);
    cairo_close_path(cr);
}

static void draw_pango_text(cairo_t *cr, const char *text, const char *font, double x, double y, double max_w,
                            double r, double g, double b, double a, int *out_w, int *out_h) {
    if (!text || !text[0]) {
        if (out_w) *out_w = 0;
        if (out_h) *out_h = 0;
        return;
    }
    PangoLayout *layout = pango_cairo_create_layout(cr);
    PangoFontDescription *desc = pango_font_description_from_string(font);
    pango_layout_set_font_description(layout, desc);
    pango_font_description_free(desc);
    if (max_w > 0) {
        pango_layout_set_width(layout, (int)(max_w * PANGO_SCALE));
        pango_layout_set_wrap(layout, PANGO_WRAP_WORD_CHAR);
    }
    pango_layout_set_text(layout, text, -1);
    int tw = 0, th = 0;
    pango_layout_get_pixel_size(layout, &tw, &th);
    if (out_w) *out_w = tw;
    if (out_h) *out_h = th;
    if (a > 0.001) {
        cairo_save(cr);
        cairo_move_to(cr, x, y);
        cairo_set_source_rgba(cr, r, g, b, a);
        pango_cairo_show_layout(cr, layout);
        cairo_restore(cr);
    }
    g_object_unref(layout);
}

static void draw_arrow_head(cairo_t *cr, double x1, double y1, double x2, double y2, double size) {
    double ang = atan2(y2 - y1, x2 - x1);
    cairo_new_path(cr);
    cairo_move_to(cr, x2, y2);
    cairo_line_to(cr, x2 - size * cos(ang - 0.45), y2 - size * sin(ang - 0.45));
    cairo_line_to(cr, x2 - size * cos(ang + 0.45), y2 - size * sin(ang + 0.45));
    cairo_close_path(cr);
    cairo_fill(cr);
}

static bool ensure_shm(ff_overlay *ov, int w, int h) {
    if (ov->buffer && ov->buf_w == w && ov->buf_h == h) return true;
    if (ov->buffer) {
        wl_buffer_destroy(ov->buffer);
        ov->buffer = NULL;
    }
    if (ov->shm_data && ov->shm_size > 0) {
        munmap(ov->shm_data, ov->shm_size);
        ov->shm_data = NULL;
        ov->shm_size = 0;
    }
    if (w <= 0 || h <= 0 || !ov->shm) return false;
    int stride = w * 4;
    size_t size = (size_t)stride * (size_t)h;
    int fd = memfd_create("freefall-overlay", MFD_CLOEXEC);
    if (fd < 0) return false;
    if (ftruncate(fd, (off_t)size) < 0) {
        close(fd);
        return false;
    }
    uint8_t *data = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (data == MAP_FAILED) {
        close(fd);
        return false;
    }
    struct wl_shm_pool *pool = wl_shm_create_pool(ov->shm, fd, (int)size);
    close(fd);
    if (!pool) {
        munmap(data, size);
        return false;
    }
    ov->buffer = wl_shm_pool_create_buffer(pool, 0, w, h, stride, WL_SHM_FORMAT_ARGB8888);
    wl_shm_pool_destroy(pool);
    if (!ov->buffer) {
        munmap(data, size);
        return false;
    }
    ov->shm_data = data;
    ov->shm_size = size;
    ov->buf_w = w;
    ov->buf_h = h;
    return true;
}

static void update_input_region(ff_overlay *ov, bool clickable_confirm, double cx, double cy, double cw, double ch,
                                bool clickable_answer, double ax, double ay, double aw, double ah) {
    if (!ov->compositor || !ov->surface) return;
    struct wl_region *reg = wl_compositor_create_region(ov->compositor);
    if (clickable_confirm) {
        wl_region_add(reg, (int)cx, (int)cy, (int)cw, (int)ch);
    }
    if (clickable_answer) {
        wl_region_add(reg, (int)ax, (int)ay, (int)aw, (int)ah);
    }
    wl_surface_set_input_region(ov->surface, reg);
    wl_region_destroy(reg);
    ov->has_input_region = clickable_confirm || clickable_answer;
}

static void render_frame(ff_overlay *ov, double t) {
    if (!ov->configured || ov->width <= 0 || ov->height <= 0) return;
    if (!ensure_shm(ov, ov->width, ov->height)) return;

    /* Clear to 100% transparent */
    memset(ov->shm_data, 0, ov->shm_size);
    cairo_surface_t *cs = cairo_image_surface_create_for_data(ov->shm_data, CAIRO_FORMAT_ARGB32, ov->width, ov->height,
                                                              ov->width * 4);
    cairo_t *cr = cairo_create(cs);
    cairo_set_antialias(cr, CAIRO_ANTIALIAS_BEST);

    pthread_mutex_lock(&ov->mu);
    ff_overlay_state *s = &ov->st;

    if (!s->has_pos) {
        s->cur_x = ov->width * 0.5;
        s->cur_y = 74.0;
        s->target_x = s->cur_x;
        s->target_y = s->cur_y;
        s->has_pos = true;
    } else {
        /* Crisp spring-damped glide at 60fps */
        double alpha = 0.24;
        s->cur_x += (s->target_x - s->cur_x) * alpha;
        s->cur_y += (s->target_y - s->cur_y) * alpha;
    }

    /* 1. Render Guide/Draw shapes */
    for (int i = 0; i < s->n_items; i++) {
        ff_draw_item *it = &s->items[i];
        if (it->a <= 0.01) continue;
        cairo_save(cr);
        cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND);
        cairo_set_line_join(cr, CAIRO_LINE_JOIN_ROUND);
        switch (it->shape) {
            case 0: /* point */
                if (it->n_pts >= 1) {
                    double px = it->pts[0], py = it->pts[1];
                    double pulse = 14.0 + 4.0 * sin(t * 6.0);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a * 0.35);
                    cairo_arc(cr, px, py, pulse, 0, 2.0 * M_PI);
                    cairo_fill(cr);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a);
                    cairo_set_line_width(cr, 3.0);
                    cairo_arc(cr, px, py, 8.0, 0, 2.0 * M_PI);
                    cairo_stroke(cr);
                }
                break;
            case 1: /* box */
            case 2: /* highlight */
                if (it->n_pts >= 1) {
                    double x = it->pts[0], y = it->pts[1], w = it->w, h = it->h;
                    rounded_rect(cr, x, y, w, h, 8.0);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b,
                                          it->shape == 2 ? it->a * 0.25 : it->a * 0.12);
                    cairo_fill_preserve(cr);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a);
                    cairo_set_line_width(cr, it->width > 0 ? it->width : 3.0);
                    cairo_stroke(cr);
                    if (it->text && it->text[0]) {
                        int tw = 0, th = 0;
                        draw_pango_text(cr, it->text, "Sans Bold 11", 0, 0, 320, 1, 1, 1, 0, &tw, &th);
                        rounded_rect(cr, x, y - th - 14.0, tw + 16.0, th + 10.0, 6.0);
                        cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a * 0.92);
                        cairo_fill(cr);
                        draw_pango_text(cr, it->text, "Sans Bold 11", x + 8.0, y - th - 9.0, 320, 1, 1, 1, it->a, NULL,
                                        NULL);
                    }
                }
                break;
            case 3: /* circle */
                if (it->n_pts >= 1) {
                    double x = it->pts[0], y = it->pts[1], rad = it->w > 2.0 ? it->w : 24.0;
                    cairo_arc(cr, x, y, rad, 0, 2.0 * M_PI);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a * 0.14);
                    cairo_fill_preserve(cr);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a);
                    cairo_set_line_width(cr, it->width > 0 ? it->width : 3.0);
                    cairo_stroke(cr);
                }
                break;
            case 4: /* ellipse */
                if (it->n_pts >= 1 && it->w > 1.0 && it->h > 1.0) {
                    cairo_save(cr);
                    cairo_translate(cr, it->pts[0] + it->w * 0.5, it->pts[1] + it->h * 0.5);
                    cairo_scale(cr, it->w * 0.5, it->h * 0.5);
                    cairo_arc(cr, 0, 0, 1.0, 0, 2.0 * M_PI);
                    cairo_restore(cr);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a * 0.14);
                    cairo_fill_preserve(cr);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a);
                    cairo_set_line_width(cr, it->width > 0 ? it->width : 3.0);
                    cairo_stroke(cr);
                }
                break;
            case 5: /* line */
            case 6: /* arrow */
                if (it->n_pts >= 2) {
                    double x1 = it->pts[0], y1 = it->pts[1], x2 = it->pts[2], y2 = it->pts[3];
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a);
                    cairo_set_line_width(cr, it->width > 0 ? it->width : 3.5);
                    cairo_move_to(cr, x1, y1);
                    if (it->shape == 6 && !it->straight) {
                        double mx = (x1 + x2) * 0.5, my = (y1 + y2) * 0.5;
                        double dx = x2 - x1, dy = y2 - y1;
                        double cx = mx - dy * 0.14, cy = my + dx * 0.14;
                        cairo_curve_to(cr, cx, cy, cx, cy, x2, y2);
                        cairo_stroke(cr);
                        draw_arrow_head(cr, cx, cy, x2, y2, 13.0);
                    } else {
                        cairo_line_to(cr, x2, y2);
                        cairo_stroke(cr);
                        if (it->shape == 6) draw_arrow_head(cr, x1, y1, x2, y2, 13.0);
                    }
                    if (it->text && it->text[0]) {
                        int tw = 0, th = 0;
                        draw_pango_text(cr, it->text, "Sans Bold 11", 0, 0, 280, 1, 1, 1, 0, &tw, &th);
                        double lx = (x1 + x2) * 0.5 - tw * 0.5;
                        double ly = (y1 + y2) * 0.5 - th - 12.0;
                        rounded_rect(cr, lx - 8.0, ly - 4.0, tw + 16.0, th + 8.0, 6.0);
                        cairo_set_source_rgba(cr, 0.08, 0.10, 0.14, it->a * 0.88);
                        cairo_fill(cr);
                        draw_pango_text(cr, it->text, "Sans Bold 11", lx, ly, 280, 1, 1, 1, it->a, NULL, NULL);
                    }
                }
                break;
            case 7: /* stroke / pen */
            case 8: /* marker */
                if (it->n_pts >= 2) {
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->shape == 8 ? it->a * 0.42 : it->a);
                    cairo_set_line_width(cr, it->width > 0 ? it->width : (it->shape == 8 ? 14.0 : 3.5));
                    cairo_move_to(cr, it->pts[0], it->pts[1]);
                    for (int k = 1; k < it->n_pts; k++) {
                        cairo_line_to(cr, it->pts[k * 2], it->pts[k * 2 + 1]);
                    }
                    cairo_stroke(cr);
                }
                break;
            case 9: /* step badge */
                if (it->n_pts >= 1) {
                    double x = it->pts[0], y = it->pts[1];
                    cairo_arc(cr, x, y, 16.0, 0, 2.0 * M_PI);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a * 0.95);
                    cairo_fill(cr);
                    char num[16];
                    snprintf(num, sizeof(num), "%d", it->step > 0 ? it->step : 1);
                    int tw = 0, th = 0;
                    draw_pango_text(cr, num, "Sans Bold 12", 0, 0, 40, 1, 1, 1, 0, &tw, &th);
                    draw_pango_text(cr, num, "Sans Bold 12", x - tw * 0.5, y - th * 0.5, 40, 1, 1, 1, it->a, NULL, NULL);
                    if (it->text && it->text[0]) {
                        int ltw = 0, lth = 0;
                        draw_pango_text(cr, it->text, "Sans Bold 11", 0, 0, 280, 1, 1, 1, 0, &ltw, &lth);
                        rounded_rect(cr, x + 22.0, y - lth * 0.5 - 5.0, ltw + 16.0, lth + 10.0, 8.0);
                        cairo_set_source_rgba(cr, 0.08, 0.10, 0.14, it->a * 0.90);
                        cairo_fill(cr);
                        draw_pango_text(cr, it->text, "Sans Bold 11", x + 30.0, y - lth * 0.5, 280, 1, 1, 1, it->a,
                                        NULL, NULL);
                    }
                }
                break;
            case 10: /* label */
            case 11: /* card */
            case 12: /* text */
                if (it->n_pts >= 1 && it->text && it->text[0]) {
                    double x = it->pts[0], y = it->pts[1];
                    double maxw = it->shape == 11 ? 380.0 : 320.0;
                    int tw = 0, th = 0;
                    draw_pango_text(cr, it->text, it->shape == 11 ? "Sans 11" : "Sans Bold 11", 0, 0, maxw, 1, 1, 1, 0,
                                    &tw, &th);
                    rounded_rect(cr, x, y, tw + 24.0, th + 16.0, 10.0);
                    cairo_set_source_rgba(cr, 0.09, 0.11, 0.16, it->a * 0.92);
                    cairo_fill_preserve(cr);
                    cairo_set_source_rgba(cr, it->r, it->g, it->b, it->a * 0.65);
                    cairo_set_line_width(cr, 1.5);
                    cairo_stroke(cr);
                    draw_pango_text(cr, it->text, it->shape == 11 ? "Sans 11" : "Sans Bold 11", x + 12.0, y + 8.0, maxw,
                                    0.95, 0.97, 1.0, it->a, NULL, NULL);
                }
                break;
            default:
                break;
        }
        cairo_restore(cr);
    }

    /* 2. Companion Orb + Listening Rings + Status Pill */
    if (s->visible) {
        double bx = s->cur_x, by = s->cur_y;
        double base_r = 16.0;
        if (s->listening) {
            double ring_r = base_r + 8.0 + s->audio_level * 26.0 + 3.0 * sin(t * 7.0);
            cairo_set_source_rgba(cr, 0.16, 0.72, 1.0, 0.28);
            cairo_arc(cr, bx, by, ring_r, 0, 2.0 * M_PI);
            cairo_fill(cr);
            cairo_set_source_rgba(cr, 0.25, 0.85, 1.0, 0.55);
            cairo_set_line_width(cr, 2.0);
            cairo_arc(cr, bx, by, base_r + 5.0 + s->audio_level * 14.0, 0, 2.0 * M_PI);
            cairo_stroke(cr);
        }
        cairo_pattern_t *grad = cairo_pattern_create_radial(bx - 4.0, by - 4.0, 2.0, bx, by, base_r + 2.0);
        if (s->listening) {
            cairo_pattern_add_color_stop_rgba(grad, 0.0, 0.45, 0.92, 1.0, 0.98);
            cairo_pattern_add_color_stop_rgba(grad, 1.0, 0.04, 0.45, 0.95, 0.96);
        } else {
            cairo_pattern_add_color_stop_rgba(grad, 0.0, 0.35, 0.75, 1.0, 0.96);
            cairo_pattern_add_color_stop_rgba(grad, 1.0, 0.12, 0.36, 0.88, 0.94);
        }
        cairo_arc(cr, bx, by, base_r, 0, 2.0 * M_PI);
        cairo_set_source(cr, grad);
        cairo_fill(cr);
        cairo_pattern_destroy(grad);

        cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.75);
        cairo_set_line_width(cr, 1.5);
        cairo_arc(cr, bx, by, base_r, 0, 2.0 * M_PI);
        cairo_stroke(cr);

        if (s->status[0]) {
            char label[240];
            if (s->detail[0])
                snprintf(label, sizeof(label), "%s · %s", s->status, s->detail);
            else
                snprintf(label, sizeof(label), "%s", s->status);
            int tw = 0, th = 0;
            draw_pango_text(cr, label, "Sans Bold 10.5", 0, 0, 340, 1, 1, 1, 0, &tw, &th);
            double px = bx + base_r + 10.0;
            double py = by - (th + 12.0) * 0.5;
            if (px + tw + 22.0 > ov->width - 12.0) px = bx - base_r - 10.0 - (tw + 22.0);
            rounded_rect(cr, px, py, tw + 22.0, th + 12.0, (th + 12.0) * 0.5);
            cairo_set_source_rgba(cr, 0.08, 0.10, 0.15, 0.88);
            cairo_fill_preserve(cr);
            cairo_set_source_rgba(cr, 0.30, 0.72, 1.0, 0.45);
            cairo_set_line_width(cr, 1.2);
            cairo_stroke(cr);
            draw_pango_text(cr, label, "Sans Bold 10.5", px + 11.0, py + 6.0, 340, 0.96, 0.98, 1.0, 1.0, NULL, NULL);
        }
    }

    /* 3. Interactive Confirmation Pill (top-center) */
    bool clickable_confirm = false;
    double cx = 0, cy = 0, cw = 0, ch = 0;
    if (s->has_confirm) {
        cw = 460.0;
        int tw = 0, th = 0;
        draw_pango_text(cr, s->confirm_summary, "Sans 11", 0, 0, cw - 36.0, 1, 1, 1, 0, &tw, &th);
        ch = 74.0 + th;
        cx = (ov->width - cw) * 0.5;
        cy = 34.0;
        rounded_rect(cr, cx, cy, cw, ch, 14.0);
        cairo_set_source_rgba(cr, 0.09, 0.10, 0.14, 0.95);
        cairo_fill_preserve(cr);
        cairo_set_source_rgba(cr, 1.0, 0.65, 0.15, 0.85);
        cairo_set_line_width(cr, 2.0);
        cairo_stroke(cr);

        draw_pango_text(cr, "Confirm Action", "Sans Bold 11", cx + 18.0, cy + 12.0, cw - 36.0, 1.0, 0.78, 0.30, 1.0,
                        NULL, NULL);
        draw_pango_text(cr, s->confirm_summary, "Sans 11", cx + 18.0, cy + 34.0, cw - 36.0, 0.95, 0.96, 0.98, 1.0,
                        NULL, NULL);

        /* Countdown bar */
        double bar_y = cy + ch - 42.0;
        double bar_w = cw - 36.0;
        rounded_rect(cr, cx + 18.0, bar_y, bar_w, 4.0, 2.0);
        cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.16);
        cairo_fill(cr);
        double frac = s->confirm_fraction < 0.0 ? 0.0 : (s->confirm_fraction > 1.0 ? 1.0 : s->confirm_fraction);
        rounded_rect(cr, cx + 18.0, bar_y, bar_w * frac, 4.0, 2.0);
        cairo_set_source_rgba(cr, 1.0, 0.65, 0.15, 0.95);
        cairo_fill(cr);

        /* Deny button */
        double btn_y = cy + ch - 32.0;
        double bw = 104.0, bh = 24.0;
        double dx = cx + cw - 18.0 - bw * 2.0 - 10.0;
        ov->deny_rect[0] = dx;
        ov->deny_rect[1] = btn_y;
        ov->deny_rect[2] = bw;
        ov->deny_rect[3] = bh;
        rounded_rect(cr, dx, btn_y, bw, bh, 7.0);
        cairo_set_source_rgba(cr, 0.85, 0.24, 0.24, 0.88);
        cairo_fill(cr);
        draw_pango_text(cr, "Deny", "Sans Bold 10", dx + 34.0, btn_y + 4.0, bw, 1, 1, 1, 1, NULL, NULL);

        /* Allow button */
        double ax_btn = cx + cw - 18.0 - bw;
        ov->allow_rect[0] = ax_btn;
        ov->allow_rect[1] = btn_y;
        ov->allow_rect[2] = bw;
        ov->allow_rect[3] = bh;
        rounded_rect(cr, ax_btn, btn_y, bw, bh, 7.0);
        cairo_set_source_rgba(cr, 0.14, 0.72, 0.36, 0.92);
        cairo_fill(cr);
        draw_pango_text(cr, "Allow", "Sans Bold 10", ax_btn + 32.0, btn_y + 4.0, bw, 1, 1, 1, 1, NULL, NULL);

        clickable_confirm = true;
    }

    /* 4. Written Answer Card (bottom-right) */
    bool clickable_answer = false;
    double ax = 0, ay = 0, aw = 0, ah = 0;
    if (s->has_answer && s->answer_text[0]) {
        aw = 440.0;
        int tw = 0, th = 0;
        draw_pango_text(cr, s->answer_text, "Sans 11", 0, 0, aw - 36.0, 1, 1, 1, 0, &tw, &th);
        if (th > 360) th = 360;
        ah = th + 54.0;
        ax = ov->width - aw - 28.0;
        ay = ov->height - ah - 68.0;
        rounded_rect(cr, ax, ay, aw, ah, 14.0);
        cairo_set_source_rgba(cr, 0.08, 0.10, 0.14, 0.94);
        cairo_fill_preserve(cr);
        cairo_set_source_rgba(cr, 0.25, 0.65, 1.0, 0.55);
        cairo_set_line_width(cr, 1.5);
        cairo_stroke(cr);

        draw_pango_text(cr, "Freefall", "Sans Bold 10.5", ax + 18.0, ay + 12.0, 200.0, 0.45, 0.80, 1.0, 1.0, NULL,
                        NULL);
        ov->answer_close_rect[0] = ax + aw - 34.0;
        ov->answer_close_rect[1] = ay + 10.0;
        ov->answer_close_rect[2] = 24.0;
        ov->answer_close_rect[3] = 22.0;
        draw_pango_text(cr, "✕", "Sans Bold 11", ax + aw - 28.0, ay + 10.0, 24.0, 0.75, 0.80, 0.88, 1.0, NULL, NULL);
        draw_pango_text(cr, s->answer_text, "Sans 11", ax + 18.0, ay + 36.0, aw - 36.0, 0.95, 0.97, 1.0, 1.0, NULL,
                        NULL);
        clickable_answer = true;
    }

    pthread_mutex_unlock(&ov->mu);

    cairo_destroy(cr);
    cairo_surface_destroy(cs);

    update_input_region(ov, clickable_confirm, cx, cy, cw, ch, clickable_answer, ax, ay, aw, ah);
    wl_surface_attach(ov->surface, ov->buffer, 0, 0);
    wl_surface_damage_buffer(ov->surface, 0, 0, ov->width, ov->height);
    wl_surface_commit(ov->surface);
    wl_display_flush(ov->display);
}

/* ---------------- Wayland listeners ---------------- */

static void pointer_enter(void *data, struct wl_pointer *p, uint32_t serial, struct wl_surface *s, wl_fixed_t sx,
                          wl_fixed_t sy) {
    (void)p; (void)serial; (void)s;
    ff_overlay *ov = (ff_overlay *)data;
    ov->ptr_x = wl_fixed_to_double(sx);
    ov->ptr_y = wl_fixed_to_double(sy);
}
static void pointer_leave(void *data, struct wl_pointer *p, uint32_t serial, struct wl_surface *s) {
    (void)data; (void)p; (void)serial; (void)s;
}
static void pointer_motion(void *data, struct wl_pointer *p, uint32_t time, wl_fixed_t sx, wl_fixed_t sy) {
    (void)p; (void)time;
    ff_overlay *ov = (ff_overlay *)data;
    ov->ptr_x = wl_fixed_to_double(sx);
    ov->ptr_y = wl_fixed_to_double(sy);
}

static bool hit(const double r[4], double x, double y) {
    return x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3];
}

static void pointer_button(void *data, struct wl_pointer *p, uint32_t serial, uint32_t time, uint32_t button,
                           uint32_t state) {
    (void)p; (void)serial; (void)time;
    ff_overlay *ov = (ff_overlay *)data;
    if (button != 272 /* BTN_LEFT */ || state != WL_POINTER_BUTTON_STATE_PRESSED) return;

    int action = 0;
    char id[128] = {0};
    pthread_mutex_lock(&ov->mu);
    if (ov->st.has_confirm) {
        if (hit(ov->allow_rect, ov->ptr_x, ov->ptr_y)) {
            action = 1;
            snprintf(id, sizeof(id), "%s", ov->st.confirm_id);
            ov->st.has_confirm = false;
        } else if (hit(ov->deny_rect, ov->ptr_x, ov->ptr_y)) {
            action = 2;
            snprintf(id, sizeof(id), "%s", ov->st.confirm_id);
            ov->st.has_confirm = false;
        }
    }
    if (action == 0 && ov->st.has_answer && hit(ov->answer_close_rect, ov->ptr_x, ov->ptr_y)) {
        action = 3;
        ov->st.has_answer = false;
    }
    pthread_mutex_unlock(&ov->mu);

    if (action != 0 && ov->on_click) {
        ov->on_click(action, id, ov->userdata);
    }
}
static void pointer_axis(void *d, struct wl_pointer *p, uint32_t t, uint32_t a, wl_fixed_t v) {
    (void)d; (void)p; (void)t; (void)a; (void)v;
}
static void pointer_frame(void *d, struct wl_pointer *p) { (void)d; (void)p; }
static void pointer_axis_source(void *d, struct wl_pointer *p, uint32_t s) { (void)d; (void)p; (void)s; }
static void pointer_axis_stop(void *d, struct wl_pointer *p, uint32_t t, uint32_t a) { (void)d; (void)p; (void)t; (void)a; }
static void pointer_axis_discrete(void *d, struct wl_pointer *p, uint32_t a, int32_t dsc) { (void)d; (void)p; (void)a; (void)dsc; }

static const struct wl_pointer_listener pointer_listener = {
    .enter = pointer_enter,
    .leave = pointer_leave,
    .motion = pointer_motion,
    .button = pointer_button,
    .axis = pointer_axis,
    .frame = pointer_frame,
    .axis_source = pointer_axis_source,
    .axis_stop = pointer_axis_stop,
    .axis_discrete = pointer_axis_discrete,
};

static void seat_caps(void *data, struct wl_seat *seat, uint32_t caps) {
    ff_overlay *ov = (ff_overlay *)data;
    if ((caps & WL_SEAT_CAPABILITY_POINTER) && !ov->pointer) {
        ov->pointer = wl_seat_get_pointer(seat);
        wl_pointer_add_listener(ov->pointer, &pointer_listener, ov);
    }
}
static void seat_name(void *d, struct wl_seat *s, const char *n) { (void)d; (void)s; (void)n; }
static const struct wl_seat_listener seat_listener = {
    .capabilities = seat_caps,
    .name = seat_name,
};

static void registry_global(void *data, struct wl_registry *reg, uint32_t name, const char *iface, uint32_t ver) {
    ff_overlay *ov = (ff_overlay *)data;
    if (strcmp(iface, wl_compositor_interface.name) == 0) {
        ov->compositor = wl_registry_bind(reg, name, &wl_compositor_interface, ver < 4 ? ver : 4);
    } else if (strcmp(iface, wl_shm_interface.name) == 0) {
        ov->shm = wl_registry_bind(reg, name, &wl_shm_interface, 1);
    } else if (strcmp(iface, zwlr_layer_shell_v1_interface.name) == 0) {
        ov->layer_shell = wl_registry_bind(reg, name, &zwlr_layer_shell_v1_interface, ver < 4 ? ver : 4);
    } else if (strcmp(iface, wl_seat_interface.name) == 0 && !ov->seat) {
        ov->seat = wl_registry_bind(reg, name, &wl_seat_interface, ver < 5 ? ver : 5);
        wl_seat_add_listener(ov->seat, &seat_listener, ov);
    }
}
static void registry_remove(void *d, struct wl_registry *r, uint32_t n) { (void)d; (void)r; (void)n; }
static const struct wl_registry_listener registry_listener = {
    .global = registry_global,
    .global_remove = registry_remove,
};

static void layer_configure(void *data, struct zwlr_layer_surface_v1 *ls, uint32_t serial, uint32_t w, uint32_t h) {
    ff_overlay *ov = (ff_overlay *)data;
    zwlr_layer_surface_v1_ack_configure(ls, serial);
    if (w > 0 && h > 0) {
        ov->width = (int)w;
        ov->height = (int)h;
    }
    ov->configured = true;
}
static void layer_closed(void *data, struct zwlr_layer_surface_v1 *ls) {
    (void)ls;
    ff_overlay *ov = (ff_overlay *)data;
    ov->running = false;
}
static const struct zwlr_layer_surface_v1_listener layer_listener = {
    .configure = layer_configure,
    .closed = layer_closed,
};

static void *overlay_thread(void *arg) {
    ff_overlay *ov = (ff_overlay *)arg;
    int wl_fd = wl_display_get_fd(ov->display);
    while (ov->running) {
        while (wl_display_prepare_read(ov->display) != 0) {
            wl_display_dispatch_pending(ov->display);
        }
        wl_display_flush(ov->display);

        struct pollfd fds[2];
        fds[0].fd = wl_fd;
        fds[0].events = POLLIN;
        fds[1].fd = ov->wake_pipe[0];
        fds[1].events = POLLIN;

        /* 16 ms tick when visible/animating (~60fps), 100 ms when idle */
        int timeout_ms = 16;
        pthread_mutex_lock(&ov->mu);
        bool active = ov->st.visible || ov->st.n_items > 0 || ov->st.has_confirm || ov->st.has_answer;
        pthread_mutex_unlock(&ov->mu);
        if (!active) timeout_ms = 120;

        int ret = poll(fds, 2, timeout_ms);
        if (ret > 0 && (fds[0].revents & POLLIN)) {
            wl_display_read_events(ov->display);
            wl_display_dispatch_pending(ov->display);
        } else {
            wl_display_cancel_read(ov->display);
        }
        if (ret > 0 && (fds[1].revents & POLLIN)) {
            char drain[64];
            while (read(ov->wake_pipe[0], drain, sizeof(drain)) > 0) {}
        }
        if (!ov->running) break;
        render_frame(ov, now_sec());
    }
    return NULL;
}

static void wake_overlay(ff_overlay *ov) {
    if (!ov) return;
    char b = 1;
    ssize_t _ = write(ov->wake_pipe[1], &b, 1);
    (void)_;
}

/* ---------------- Public C FFI for Rust ---------------- */

void *ff_overlay_start(ff_overlay_click_cb on_click, void *userdata) {
    ff_overlay *ov = calloc(1, sizeof(ff_overlay));
    if (!ov) return NULL;
    if (pipe2(ov->wake_pipe, O_NONBLOCK | O_CLOEXEC) != 0) {
        free(ov);
        return NULL;
    }
    ov->display = wl_display_connect(NULL);
    if (!ov->display) {
        close(ov->wake_pipe[0]);
        close(ov->wake_pipe[1]);
        free(ov);
        return NULL;
    }
    ov->registry = wl_display_get_registry(ov->display);
    wl_registry_add_listener(ov->registry, &registry_listener, ov);
    wl_display_roundtrip(ov->display);

    if (!ov->compositor || !ov->shm || !ov->layer_shell) {
        wl_display_disconnect(ov->display);
        close(ov->wake_pipe[0]);
        close(ov->wake_pipe[1]);
        free(ov);
        return NULL;
    }

    ov->surface = wl_compositor_create_surface(ov->compositor);
    ov->layer_surface = zwlr_layer_shell_v1_get_layer_surface(
        ov->layer_shell, ov->surface, NULL, ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY, "freefall-overlay");
    zwlr_layer_surface_v1_set_anchor(ov->layer_surface,
                                     ZWLR_LAYER_SURFACE_V1_ANCHOR_TOP | ZWLR_LAYER_SURFACE_V1_ANCHOR_BOTTOM |
                                         ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT | ZWLR_LAYER_SURFACE_V1_ANCHOR_RIGHT);
    zwlr_layer_surface_v1_set_exclusive_zone(ov->layer_surface, -1);
    zwlr_layer_surface_v1_set_keyboard_interactivity(ov->layer_surface,
                                                     ZWLR_LAYER_SURFACE_V1_KEYBOARD_INTERACTIVITY_NONE);
    zwlr_layer_surface_v1_add_listener(ov->layer_surface, &layer_listener, ov);

    /* Start completely click-through */
    struct wl_region *empty = wl_compositor_create_region(ov->compositor);
    wl_surface_set_input_region(ov->surface, empty);
    wl_region_destroy(empty);

    wl_surface_commit(ov->surface);
    wl_display_roundtrip(ov->display);

    pthread_mutex_init(&ov->mu, NULL);
    ov->on_click = on_click;
    ov->userdata = userdata;
    ov->running = true;
    ov->st.visible = true;
    snprintf(ov->st.status, sizeof(ov->st.status), "Ready");

    if (pthread_create(&ov->thread, NULL, overlay_thread, ov) != 0) {
        ov->running = false;
        wl_display_disconnect(ov->display);
        close(ov->wake_pipe[0]);
        close(ov->wake_pipe[1]);
        free(ov);
        return NULL;
    }
    return ov;
}

void ff_overlay_stop(void *ptr) {
    if (!ptr) return;
    ff_overlay *ov = (ff_overlay *)ptr;
    ov->running = false;
    wake_overlay(ov);
    pthread_join(ov->thread, NULL);
    if (ov->buffer) wl_buffer_destroy(ov->buffer);
    if (ov->shm_data && ov->shm_size > 0) munmap(ov->shm_data, ov->shm_size);
    if (ov->layer_surface) zwlr_layer_surface_v1_destroy(ov->layer_surface);
    if (ov->surface) wl_surface_destroy(ov->surface);
    if (ov->pointer) wl_pointer_destroy(ov->pointer);
    if (ov->seat) wl_seat_destroy(ov->seat);
    if (ov->layer_shell) zwlr_layer_shell_v1_destroy(ov->layer_shell);
    if (ov->shm) wl_shm_destroy(ov->shm);
    if (ov->compositor) wl_compositor_destroy(ov->compositor);
    if (ov->registry) wl_registry_destroy(ov->registry);
    if (ov->display) wl_display_disconnect(ov->display);
    close(ov->wake_pipe[0]);
    close(ov->wake_pipe[1]);
    free_items(ov->st.items, ov->st.n_items);
    pthread_mutex_destroy(&ov->mu);
    free(ov);
}

void ff_overlay_set_companion(void *ptr, int visible, double tx, double ty, int listening, double audio_level,
                              const char *status, const char *detail) {
    if (!ptr) return;
    ff_overlay *ov = (ff_overlay *)ptr;
    pthread_mutex_lock(&ov->mu);
    ov->st.visible = visible != 0;
    if (tx >= 0.0 && ty >= 0.0) {
        ov->st.target_x = tx;
        ov->st.target_y = ty;
    }
    ov->st.listening = listening != 0;
    ov->st.audio_level = audio_level;
    if (status) snprintf(ov->st.status, sizeof(ov->st.status), "%s", status);
    if (detail) snprintf(ov->st.detail, sizeof(ov->st.detail), "%s", detail);
    pthread_mutex_unlock(&ov->mu);
    wake_overlay(ov);
}

void ff_overlay_set_confirm(void *ptr, int active, const char *id, const char *summary, double fraction) {
    if (!ptr) return;
    ff_overlay *ov = (ff_overlay *)ptr;
    pthread_mutex_lock(&ov->mu);
    ov->st.has_confirm = active != 0;
    if (id) snprintf(ov->st.confirm_id, sizeof(ov->st.confirm_id), "%s", id);
    if (summary) snprintf(ov->st.confirm_summary, sizeof(ov->st.confirm_summary), "%s", summary);
    ov->st.confirm_fraction = fraction;
    pthread_mutex_unlock(&ov->mu);
    wake_overlay(ov);
}

void ff_overlay_set_answer(void *ptr, int active, const char *text) {
    if (!ptr) return;
    ff_overlay *ov = (ff_overlay *)ptr;
    pthread_mutex_lock(&ov->mu);
    ov->st.has_answer = active != 0;
    if (text) snprintf(ov->st.answer_text, sizeof(ov->st.answer_text), "%s", text);
    pthread_mutex_unlock(&ov->mu);
    wake_overlay(ov);
}

void ff_overlay_set_drawings(void *ptr, const ff_draw_item *items, int n_items) {
    if (!ptr) return;
    ff_overlay *ov = (ff_overlay *)ptr;
    ff_draw_item *copy = NULL;
    if (n_items > 0 && items) {
        copy = calloc((size_t)n_items, sizeof(ff_draw_item));
        for (int i = 0; i < n_items; i++) {
            copy[i] = items[i];
            if (items[i].n_pts > 0 && items[i].pts) {
                size_t bytes = (size_t)items[i].n_pts * 2 * sizeof(double);
                copy[i].pts = malloc(bytes);
                memcpy(copy[i].pts, items[i].pts, bytes);
            } else {
                copy[i].pts = NULL;
            }
            copy[i].text = items[i].text ? strdup(items[i].text) : NULL;
        }
    }
    pthread_mutex_lock(&ov->mu);
    free_items(ov->st.items, ov->st.n_items);
    ov->st.items = copy;
    ov->st.n_items = n_items;
    pthread_mutex_unlock(&ov->mu);
    wake_overlay(ov);
}
