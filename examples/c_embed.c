#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "musir.h"

int main(void) {
    const char* ver = musir_version();
    printf("[C-ABI] Linked MusIR v%s\n", ver);

    const char* mll_src =
        "BPM 120;\n"
        "1: C4: 1/8\n"
        "1: E4: 1/8\n"
        "1: G4: 1/8\n"
        "1: C4: 1/8\n"
        "1: E4: 1/8\n"
        "1: G4: 1/8\n";

    char* gml = musir_convert_text("mll", "gml", mll_src);
    if (!gml) {
        fprintf(stderr, "[C-ABI ERROR] MLL -> GML conversion failed\n");
        return 1;
    }

    char* xml = musir_convert_text("gml", "musicxml", gml);
    if (!xml) {
        fprintf(stderr, "[C-ABI ERROR] GML -> MusicXML conversion failed\n");
        musir_free_string(gml);
        return 1;
    }

    double dcog = musir_cognitive_distance("mll", mll_src, "musicxml", xml);
    char* svg = musir_render_gml_svg("mll", mll_src);

    printf("[C-ABI] MLL -> GML (%zu bytes) -> MusicXML (%zu bytes)\n", strlen(gml), strlen(xml));
    printf("[C-ABI] Cross-format d_cog = %.6f | SVG bytes = %zu\n", dcog, svg ? strlen(svg) : 0);

    int ok = (dcog >= 0.0 && dcog < 1e-9 && svg != NULL && strncmp(svg, "<svg", 4) == 0);

    musir_free_string(gml);
    musir_free_string(xml);
    musir_free_string(svg);

    if (!ok) {
        fprintf(stderr, "[C-ABI ERROR] Fidelity or SVG check failed\n");
        return 1;
    }
    printf("[C-ABI OK] All C-ABI checks passed.\n");
    return 0;
}
