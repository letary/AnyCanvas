// JNI trampolines over the C API (include/anycanvas/anycanvas.h) for io.letary.anycanvas.Svg. Built
// into the host's native library next to the Rust core, never on its own. A draw list comes back as
// Object[]{ float[] words, byte[] strings }, the strings NUL-terminated UTF-8 back to back.
#include <jni.h>

#include "anycanvas/anycanvas.h"

#include <cstring>

namespace {

jobjectArray packDrawList(JNIEnv* env, const ac_drawlist& list) {
  jfloatArray words = env->NewFloatArray(list.wordCount);
  if (list.wordCount > 0) env->SetFloatArrayRegion(words, 0, list.wordCount, list.words);
  size_t total = 0;
  for (int32_t i = 0; i < list.stringCount; i++) total += std::strlen(list.strings[i]) + 1;
  jbyteArray strings = env->NewByteArray((jsize)total);
  if (total > 0) {
    auto* bytes = static_cast<char*>(env->GetPrimitiveArrayCritical(strings, nullptr));
    size_t at = 0;
    for (int32_t i = 0; i < list.stringCount; i++) {
      const size_t n = std::strlen(list.strings[i]) + 1;   // with its NUL
      std::memcpy(bytes + at, list.strings[i], n);
      at += n;
    }
    env->ReleasePrimitiveArrayCritical(strings, bytes, 0);
  }
  jobjectArray result = env->NewObjectArray(2, env->FindClass("java/lang/Object"), nullptr);
  env->SetObjectArrayElement(result, 0, words);
  env->SetObjectArrayElement(result, 1, strings);
  return result;
}

}  // namespace

extern "C" {

JNIEXPORT jlong JNICALL Java_io_letary_anycanvas_Svg_nativeParse(JNIEnv* env, jclass, jbyteArray markup) {
  const jsize n = markup ? env->GetArrayLength(markup) : 0;
  if (n <= 0) return 0;
  void* bytes = env->GetPrimitiveArrayCritical(markup, nullptr);
  ac_svg* svg = ac_svg_parse(bytes, (size_t)n);   // copies the markup
  env->ReleasePrimitiveArrayCritical(markup, bytes, JNI_ABORT);
  return reinterpret_cast<jlong>(svg);
}

JNIEXPORT void JNICALL Java_io_letary_anycanvas_Svg_nativeFree(JNIEnv*, jclass, jlong svg) {
  ac_svg_free(reinterpret_cast<ac_svg*>(svg));
}

JNIEXPORT void JNICALL Java_io_letary_anycanvas_Svg_nativeSize(JNIEnv* env, jclass, jlong svg, jfloatArray out) {
  float wh[2] = { 0, 0 };
  ac_svg_size(reinterpret_cast<const ac_svg*>(svg), &wh[0], &wh[1]);
  env->SetFloatArrayRegion(out, 0, 2, wh);
}

JNIEXPORT jobjectArray JNICALL Java_io_letary_anycanvas_Svg_nativeDraw(JNIEnv* env, jclass, jlong svg, jfloat w, jfloat h, jboolean hasTint, jint tintArgb) {
  const float tint[4] = {
    ((tintArgb >> 16) & 0xff) / 255.0f, ((tintArgb >> 8) & 0xff) / 255.0f, (tintArgb & 0xff) / 255.0f, ((tintArgb >> 24) & 0xff) / 255.0f,
  };
  ac_drawlist list = {};
  ac_list* owner = ac_svg_draw(reinterpret_cast<const ac_svg*>(svg), w, h, hasTint ? tint : nullptr, &list);
  jobjectArray result = packDrawList(env, list);
  ac_list_free(owner);
  return result;
}

JNIEXPORT jboolean JNICALL Java_io_letary_anycanvas_Svg_nativeLooksLikeSvg(JNIEnv* env, jclass, jbyteArray bytes) {
  jbyte head[512];
  const jsize n = bytes ? env->GetArrayLength(bytes) : 0;
  const jsize len = n < (jsize)sizeof(head) ? n : (jsize)sizeof(head);
  if (len <= 0) return JNI_FALSE;
  env->GetByteArrayRegion(bytes, 0, len, head);
  return ac_looks_like_svg(head, (size_t)len) ? JNI_TRUE : JNI_FALSE;
}

}  // extern "C"
