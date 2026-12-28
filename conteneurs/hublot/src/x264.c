/* Le pont vers x264 : ses réglages sont une grande structure C, que ce fichier
 * garde pour lui. Côté Rust, voir video.rs. */

#include <stdint.h>
#include <stdlib.h>
#include <x264.h>

typedef struct {
    x264_t *x264;
    x264_param_t reglages;
} hublot_x264;

/* La cadence dite à x264, qui ne la change plus une fois ouvert. */
#define CADENCE 30

/* Un encodeur qui suit l'heure des images les garde une image de trop. Celui-ci
 * les croit régulières : le plafond est donné par image, et non par seconde. */
static void regler(x264_param_t *p, int images, int debit, float nettete) {
    int par_image = debit / images;
    p->rc.f_rf_constant = nettete;
    p->rc.i_vbv_max_bitrate = par_image * CADENCE;
    /* Une demi-seconde de réserve : une image chargée ne prend pas de retard. */
    p->rc.i_vbv_buffer_size = debit / 2 > par_image ? debit / 2 : par_image;
}

hublot_x264 *hublot_x264_ouvrir(int largeur, int hauteur, int images, int debit, float nettete, int fils) {
    hublot_x264 *h = calloc(1, sizeof *h);
    if (!h) return NULL;
    x264_param_t *p = &h->reglages;
    if (x264_param_default_preset(p, "superfast", "zerolatency") < 0) goto echec;
    p->i_log_level = X264_LOG_ERROR;
    p->i_width = largeur;
    p->i_height = hauteur;
    p->i_csp = X264_CSP_I420;
    p->i_threads = fils;
    p->i_fps_num = CADENCE;
    p->i_fps_den = 1;
    /* Une image clé seulement quand on la demande. */
    p->i_keyint_max = X264_KEYINT_MAX_INFINITE;
    p->i_scenecut_threshold = 0;
    p->b_repeat_headers = 1;
    p->b_annexb = 1;
    p->vui.b_fullrange = 0;
    p->vui.i_colorprim = p->vui.i_transfer = p->vui.i_colmatrix = 1; /* BT.709 */
    p->rc.i_rc_method = X264_RC_CRF;
    regler(p, images, debit, nettete);
    if (x264_param_apply_profile(p, "high") < 0) goto echec;
    h->x264 = x264_encoder_open(p);
    if (!h->x264) goto echec;
    return h;
echec:
    free(h);
    return NULL;
}

/* Le débit ne peut ni apparaître ni disparaître en route : rouvrir. */
int hublot_x264_regler(hublot_x264 *h, int images, int debit, float nettete) {
    regler(&h->reglages, images, debit, nettete);
    return x264_encoder_reconfig(h->x264, &h->reglages);
}

/* Rend la taille des octets, qui valent jusqu'à l'appel suivant ; négatif en
 * cas d'échec. */
int hublot_x264_encoder(hublot_x264 *h, uint8_t *const plans[3], const int pas[3],
                        int64_t rang, int cle, const uint8_t **octets) {
    x264_picture_t image, sortie;
    x264_nal_t *nal;
    int nombre;
    x264_picture_init(&image);
    image.i_type = cle ? X264_TYPE_IDR : X264_TYPE_AUTO;
    image.i_pts = rang;
    image.img.i_csp = X264_CSP_I420;
    image.img.i_plane = 3;
    for (int i = 0; i < 3; i++) {
        image.img.plane[i] = plans[i];
        image.img.i_stride[i] = pas[i];
    }
    int taille = x264_encoder_encode(h->x264, &nal, &nombre, &image, &sortie);
    if (taille > 0) *octets = nal[0].p_payload;
    return taille;
}

void hublot_x264_fermer(hublot_x264 *h) {
    x264_encoder_close(h->x264);
    free(h);
}
