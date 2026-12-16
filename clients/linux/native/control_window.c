/*
 * Freefall Native Control Center Window for Fedora KDE Plasma 6.
 *
 * Uses GTK3 + WebKit2GTK-4.1 (natively on Wayland) to host the Freefall
 * Control Center, Onboarding, Settings, KDE Wallet Key Manager, and Six-Clocks
 * History UI with zero external network assets and sub-millisecond JS <-> Rust bridge.
 *
 * Closing the window hides it to the KDE Plasma system tray; clicking the tray
 * icon toggles visibility instantly.
 */
#include <gtk/gtk.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#include <webkit2/webkit2.h>

typedef void (*ff_ui_msg_cb)(const char *json, void *userdata);

typedef struct {
    GtkWidget *window;
    WebKitWebView *webview;
    ff_ui_msg_cb on_msg;
    void *userdata;
    char *initial_html;
    bool ready;
    pthread_t thread;
} ff_window;

static void on_script_message(WebKitUserContentManager *mgr, WebKitJavascriptResult *res, gpointer user_data) {
    (void)mgr;
    ff_window *win = (ff_window *)user_data;
    if (!win || !win->on_msg || !res) return;
    JSCValue *val = webkit_javascript_result_get_js_value(res);
    if (val && jsc_value_is_string(val)) {
        char *str = jsc_value_to_string(val);
        if (str) {
            win->on_msg(str, win->userdata);
            g_free(str);
        }
    }
}

static gboolean on_delete_event(GtkWidget *widget, GdkEvent *event, gpointer user_data) {
    (void)event;
    ff_window *win = (ff_window *)user_data;
    gtk_widget_hide(widget);
    /* Notify Rust so closing the window exits Freefall cleanly (no terminal kill needed). */
    if (win && win->on_msg) {
        win->on_msg("{\"cmd\":\"quit\"}", win->userdata);
    }
    return TRUE;
}

static gboolean idle_hide(gpointer data) {
    ff_window *win = (ff_window *)data;
    if (win && win->window) {
        gtk_widget_hide(win->window);
    }
    return G_SOURCE_REMOVE;
}

static gboolean idle_toggle_visible(gpointer data) {
    ff_window *win = (ff_window *)data;
    if (!win || !win->window) return G_SOURCE_REMOVE;
    if (gtk_widget_get_visible(win->window)) {
        gtk_widget_hide(win->window);
    } else {
        gtk_widget_show_all(win->window);
        gtk_window_present(GTK_WINDOW(win->window));
    }
    return G_SOURCE_REMOVE;
}

static gboolean idle_show(gpointer data) {
    ff_window *win = (ff_window *)data;
    if (!win || !win->window) return G_SOURCE_REMOVE;
    gtk_widget_show_all(win->window);
    gtk_window_present(GTK_WINDOW(win->window));
    return G_SOURCE_REMOVE;
}

typedef struct {
    ff_window *win;
    char *script;
} eval_req;

static gboolean idle_eval_js(gpointer data) {
    eval_req *req = (eval_req *)data;
    if (req && req->win && req->win->webview && req->script) {
        webkit_web_view_evaluate_javascript(req->win->webview, req->script, -1, NULL, NULL, NULL, NULL, NULL);
    }
    if (req) {
        free(req->script);
        free(req);
    }
    return G_SOURCE_REMOVE;
}

static gboolean idle_quit(gpointer data) {
    (void)data;
    gtk_main_quit();
    return G_SOURCE_REMOVE;
}

static void *gtk_thread(void *arg) {
    ff_window *win = (ff_window *)arg;
    int argc = 0;
    char **argv = NULL;
    if (!gtk_init_check(&argc, &argv)) {
        return NULL;
    }

    GtkWidget *w = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(w), "Freefall");
    gtk_window_set_default_size(GTK_WINDOW(w), 470, 700);
    gtk_window_set_position(GTK_WINDOW(w), GTK_WIN_POS_CENTER);
    g_signal_connect(w, "delete-event", G_CALLBACK(on_delete_event), win);

    WebKitUserContentManager *ucm = webkit_user_content_manager_new();
    g_signal_connect(ucm, "script-message-received::freefall", G_CALLBACK(on_script_message), win);
    webkit_user_content_manager_register_script_message_handler(ucm, "freefall");

    WebKitWebView *wv = WEBKIT_WEB_VIEW(webkit_web_view_new_with_user_content_manager(ucm));
    WebKitSettings *settings = webkit_web_view_get_settings(wv);
    webkit_settings_set_enable_javascript(settings, TRUE);
    webkit_settings_set_enable_developer_extras(settings, FALSE);

    GdkRGBA bg = {0.07, 0.08, 0.11, 1.0};
    webkit_web_view_set_background_color(wv, &bg);

    gtk_container_add(GTK_CONTAINER(w), GTK_WIDGET(wv));
    win->window = w;
    win->webview = wv;

    if (win->initial_html) {
        webkit_web_view_load_html(wv, win->initial_html, "http://127.0.0.1/");
    }

    gtk_widget_show_all(w);
    win->ready = true;
    gtk_main();
    return NULL;
}

void *ff_window_start(const char *html, ff_ui_msg_cb on_msg, void *userdata) {
    ff_window *win = calloc(1, sizeof(ff_window));
    if (!win) return NULL;
    win->initial_html = html ? strdup(html) : strdup("<html><body>Freefall</body></html>");
    win->on_msg = on_msg;
    win->userdata = userdata;
    if (pthread_create(&win->thread, NULL, gtk_thread, win) != 0) {
        free(win->initial_html);
        free(win);
        return NULL;
    }
    return win;
}

void ff_window_toggle(void *ptr) {
    if (!ptr) return;
    g_idle_add(idle_toggle_visible, ptr);
}

void ff_window_show(void *ptr) {
    if (!ptr) return;
    g_idle_add(idle_show, ptr);
}

void ff_window_hide(void *ptr) {
    if (!ptr) return;
    g_idle_add(idle_hide, ptr);
}

void ff_window_eval_js(void *ptr, const char *script) {
    if (!ptr || !script) return;
    ff_window *win = (ff_window *)ptr;
    if (!win->ready) return;
    eval_req *req = calloc(1, sizeof(eval_req));
    if (!req) return;
    req->win = win;
    req->script = strdup(script);
    g_idle_add(idle_eval_js, req);
}

void ff_window_stop(void *ptr) {
    if (!ptr) return;
    ff_window *win = (ff_window *)ptr;
    g_idle_add(idle_quit, win);
    pthread_join(win->thread, NULL);
    free(win->initial_html);
    free(win);
}
