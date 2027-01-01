# Keep VERIDEX JNI bridge and Kotlinx Serialization models
-keep class com.veridex.app.bridge.** { *; }
-keepclassmembers class com.veridex.app.bridge.** {
    native <methods>;
}
-keepattributes *Annotation*, InnerClasses, Signature
-keep,allowobfuscation,allowshrinking interface kotlinx.serialization.**
-keepclassmembers class kotlinx.serialization.json.** { *** Companion; }
