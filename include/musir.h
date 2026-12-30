#ifndef MUSIR_H
#define MUSIR_H

#ifdef __cplusplus
extern "C" {
#endif

const char* musir_version(void);
char* musir_convert_text(const char* in_fmt, const char* out_fmt, const char* input_utf8);
char* musir_render_gml_svg(const char* in_fmt, const char* input_utf8);
double musir_cognitive_distance(
    const char* fmt_a,
    const char* src_a,
    const char* fmt_b,
    const char* src_b
);
void musir_free_string(char* ptr_str);

#ifdef __cplusplus
}
#endif

#endif /* MUSIR_H */
