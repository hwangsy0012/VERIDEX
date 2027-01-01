package com.veridex.app.bridge

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

@Serializable
data class ExtraField(
    val label: String = "",
    val value: String = "",
)

@Serializable
data class ForeignProfile(
    @SerialName("language_hint") val languageHint: String = "EN/Foreign",
    val name: String = "",
    val credentials: List<String> = emptyList(),
    val company: String = "",
    val department: String = "",
    val title: String = "",
    @SerialName("secondary_affiliations") val secondaryAffiliations: List<String> = emptyList(),
    val mobiles: List<String> = emptyList(),
    val phones: List<String> = emptyList(),
    @SerialName("direct_phones") val directPhones: List<String> = emptyList(),
    val faxes: List<String> = emptyList(),
    val emails: List<String> = emptyList(),
    @SerialName("postal_code") val postalCode: String = "",
    val addresses: List<String> = emptyList(),
    val websites: List<String> = emptyList(),
    @SerialName("sns_links") val snsLinks: List<String> = emptyList(),
    @SerialName("business_areas") val businessAreas: List<String> = emptyList(),
    @SerialName("career_history") val careerHistory: List<String> = emptyList(),
    val slogan: String = "",
    @SerialName("raw_ocr_text") val rawOcrText: String = "",
) {
    fun isEffectivelyEmpty(): Boolean =
        name.isBlank() && company.isBlank() && department.isBlank() && title.isBlank() &&
            mobiles.isEmpty() && phones.isEmpty() && emails.isEmpty() && addresses.isEmpty() &&
            websites.isEmpty() && snsLinks.isEmpty() && credentials.isEmpty() && slogan.isBlank()
}

@Serializable
data class ContactProfile(
    val name: String = "",
    @SerialName("name_hanja") val nameHanja: String = "",
    @SerialName("name_sub") val nameSub: String = "",
    val credentials: List<String> = emptyList(),
    val company: String = "",
    @SerialName("company_sub") val companySub: String = "",
    val department: String = "",
    val title: String = "",
    @SerialName("secondary_affiliations") val secondaryAffiliations: List<String> = emptyList(),
    val mobiles: List<String> = emptyList(),
    val phones: List<String> = emptyList(),
    @SerialName("direct_phones") val directPhones: List<String> = emptyList(),
    val faxes: List<String> = emptyList(),
    val emails: List<String> = emptyList(),
    @SerialName("postal_code") val postalCode: String = "",
    val addresses: List<String> = emptyList(),
    val websites: List<String> = emptyList(),
    @SerialName("sns_links") val snsLinks: List<String> = emptyList(),
    @SerialName("business_areas") val businessAreas: List<String> = emptyList(),
    @SerialName("career_history") val careerHistory: List<String> = emptyList(),
    val certifications: List<String> = emptyList(),
    val slogan: String = "",
    @SerialName("extra_fields") val extraFields: List<ExtraField> = emptyList(),
    @SerialName("raw_ocr_text") val rawOcrText: String = "",
    @SerialName("foreign_profile") val foreignProfile: ForeignProfile? = null,
) {
    fun displayName(): String =
        name.ifBlank { nameSub }.ifBlank { company }.ifBlank { "(이름 없음)" }

    fun displayCompany(): String =
        company.ifBlank { companySub }.ifBlank { "(소속 없음)" }

    fun roleSummary(): String =
        listOf(department.trim(), title.trim()).filter { it.isNotEmpty() }.joinToString(" / ")

    fun primaryPhone(): String? =
        mobiles.firstOrNull { it.isNotBlank() }
            ?: directPhones.firstOrNull { it.isNotBlank() }
            ?: phones.firstOrNull { it.isNotBlank() }

    fun hasForeignProfile(): Boolean =
        (foreignProfile != null && !foreignProfile.isEffectivelyEmpty()) ||
            nameSub.isNotBlank() || companySub.isNotBlank()

    fun companyInitials(): String {
        val cleaned = displayCompany()
            .replace("(주)", "")
            .replace("(재)", "")
            .replace("(사)", "")
            .trim()
        return cleaned.take(2).ifEmpty { "VX" }
    }
}

@Serializable
data class CropRegions(
    @SerialName("logo_bbox") val logoBbox: List<Float>? = null,
    @SerialName("portrait_bbox") val portraitBbox: List<Float>? = null,
)

@Serializable
data class CardAssets(
    @SerialName("original_front") val originalFront: String? = null,
    @SerialName("original_back") val originalBack: String? = null,
    val logo: String? = null,
    val portrait: String? = null,
    val background: String? = null,
    @SerialName("crop_regions") val cropRegions: CropRegions = CropRegions(),
)

@Serializable
data class VisualTheme(
    @SerialName("background_type") val backgroundType: String = "solid",
    @SerialName("primary_color") val primaryColor: String = "#1E293B",
    @SerialName("secondary_color") val secondaryColor: String = "#334155",
    @SerialName("accent_color") val accentColor: String = "#C59A3D",
    @SerialName("recommended_text_color") val recommendedTextColor: String = "#F8FAFC",
    @SerialName("color_family") val colorFamily: String = "navy_blue",
    @SerialName("gradient_angle_deg") val gradientAngleDeg: Float = 135f,
    @SerialName("overlay_opacity") val overlayOpacity: Float = 0.25f,
)

@Serializable
data class CardMemo(
    val id: String = "",
    @SerialName("field_tag") val fieldTag: JsonElement? = null,
    val content: String = "",
    @SerialName("is_important") val isImportant: Boolean = false,
    @SerialName("is_deleted") val isDeleted: Boolean = false,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
) {
    fun tagLabelKo(): String {
        val el = fieldTag ?: return "일반"
        val raw = if (el is kotlinx.serialization.json.JsonObject) {
            el["custom"]?.toString()?.trim('"') ?: el.entries.firstOrNull()?.value?.toString()?.trim('"') ?: ""
        } else {
            el.toString().trim('"')
        }
        return when (raw) {
            "general" -> "일반"
            "company" -> "회사"
            "department_title" -> "부서/직책"
            "phone" -> "연락처"
            "email" -> "이메일"
            "address" -> "주소"
            "meeting" -> "미팅"
            else -> raw.ifBlank { "일반" }
        }
    }
}

@Serializable
data class BusinessCard(
    @SerialName("schema_version") val schemaVersion: Int = 1,
    val id: String = "",
    val revision: Long = 1,
    @SerialName("created_at") val createdAt: String = "2027-01-01T00:00:00Z",
    @SerialName("updated_at") val updatedAt: String = "2027-01-01T00:00:00Z",
    @SerialName("last_modified_device") val lastModifiedDevice: String = "S23Ultra",
    @SerialName("is_deleted") val isDeleted: Boolean = false,
    val profile: ContactProfile = ContactProfile(),
    val assets: CardAssets = CardAssets(),
    @SerialName("visual_theme") val visualTheme: VisualTheme = VisualTheme(),
    val memos: List<CardMemo> = emptyList(),
    @SerialName("device_sync_flags") val deviceSyncFlags: Map<String, Boolean> = emptyMap(),
) {
    fun activeMemos(): List<CardMemo> = memos.filter { !it.isDeleted }
    fun importantMemoCount(): Int = activeMemos().count { it.isImportant }
}

@Serializable
data class SearchHitDto(
    val card: BusinessCard,
    @SerialName("matched_in_memo") val matchedInMemo: Boolean = false,
)

@Serializable
data class SyncDeviceSlot(
    val name: String,
    @SerialName("column_name") val columnName: String,
    @SerialName("registered_at") val registeredAt: String = "",
    @SerialName("last_synced_at") val lastSyncedAt: String = "",
)

@Serializable
data class SyncReportDto(
    val pushed: Int = 0,
    val pulled: Int = 0,
    val merged: Int = 0,
    val skipped: Int = 0,
    @SerialName("profile_conflicts") val profileConflicts: Int = 0,
    @SerialName("memos_added_from_remote") val memosAddedFromRemote: Int = 0,
    @SerialName("index_updated") val indexUpdated: Boolean = false,
    @SerialName("summary_ko") val summaryKo: String = "",
)

@Serializable
data class DuplicateMatchDto(
    @SerialName("existing_card_id") val existingCardId: String,
    @SerialName("existing_name") val existingName: String,
    @SerialName("existing_company") val existingCompany: String,
    @SerialName("reasons_ko") val reasonsKo: List<String> = emptyList(),
)

@Serializable
data class AiProviderConfig(
    val mode: String = "ai_with_local_fallback",
    val provider: String = "gemini",
    val model: String = "gemini-helium",
    val endpoint: String = "https://generativelanguage.googleapis.com/v1beta",
)

@Serializable
data class AiConnectionTestReport(
    val ok: Boolean,
    val provider: String = "gemini",
    val model: String = "",
    val endpoint: String = "",
    @SerialName("status_code") val statusCode: Int? = null,
    @SerialName("latency_ms") val latencyMs: Long = 0,
    @SerialName("summary_ko") val summaryKo: String = "",
    @SerialName("detail_ko") val detailKo: String = "",
)

@Serializable
data class MobileExtractionDto(
    @SerialName("rectified_png_b64") val rectifiedPngB64: String,
    val profile: ContactProfile,
    @SerialName("visual_theme") val visualTheme: VisualTheme,
    @SerialName("logo_png_b64") val logoPngB64: String? = null,
    @SerialName("logo_bbox") val logoBbox: List<Float>? = null,
    @SerialName("portrait_png_b64") val portraitPngB64: String? = null,
    @SerialName("portrait_bbox") val portraitBbox: List<Float>? = null,
    @SerialName("used_ai") val usedAi: Boolean = false,
    @SerialName("fallback_notice") val fallbackNotice: String? = null,
)

@Serializable
data class SheetLocalCardDto(
    val index: Int,
    val bounds: List<Float>,
    val confidence: Float = 0f,
    @SerialName("image_b64") val imageB64: String,
)

@Serializable
data class SheetLocalResultDto(
    @SerialName("cards") val cards: List<SheetLocalCardDto> = emptyList(),
)

@Serializable
data class SheetAiCardDto(
    val index: Int,
    val bounds: List<Float>,
    @SerialName("rotation_deg") val rotationDeg: Int = 0,
    val extraction: MobileExtractionDto,
)

@Serializable
data class SheetAiResultDto(
    val cards: List<SheetAiCardDto> = emptyList(),
)

@Serializable
data class CropVisualResultDto(
    @SerialName("logo_png_b64") val logoPngB64: String? = null,
    @SerialName("portrait_png_b64") val portraitPngB64: String? = null,
    @SerialName("logo_bbox") val logoBbox: List<Float>? = null,
    @SerialName("portrait_bbox") val portraitBbox: List<Float>? = null,
    val theme: VisualTheme,
)

@Serializable
data class ExternalOcrLine(
    val text: String,
    val x: Float,
    val y: Float,
    val w: Float,
    val h: Float,
)

@Serializable
data class SyncSettings(
    val mode: String = "disabled", // disabled | sqlite_file_db | local_folder | google_drive_api
    @SerialName("local_folder_path") val localFolderPath: String = "",
    @SerialName("gdrive_folder_name") val gdriveFolderName: String = "Veridex",
    @SerialName("gdrive_folder_id") val gdriveFolderId: String? = null,
    @SerialName("device_name") val deviceName: String = "S23Ultra",
    @SerialName("sqlite_file_path") val sqliteFilePath: String = "",
    @SerialName("sqlite_saf_uri") val sqliteSafUri: String = "",
    @SerialName("sqlite_encrypted") val sqliteEncrypted: Boolean = true,
)

@Serializable
data class DeviceLimitPayload(
    @SerialName("incoming_device") val incomingDevice: String,
    @SerialName("existing_devices") val existingDevices: List<SyncDeviceSlot>,
)

object VeridexHelpers {
    const val MAX_OVERLAY_OPACITY: Float = 0.85f
    const val DEFAULT_GLOBAL_OVERLAY_OPACITY: Float = 0.25f

    val MEMO_TAGS = listOf("일반", "회사", "부서/직책", "연락처", "이메일", "주소", "미팅")
    val COLOR_FILTERS = listOf(
        "" to "전체 색상",
        "navy_blue" to "네이비·블루",
        "green_teal" to "그린·틸",
        "red_burgundy" to "레드·버건디",
        "gold_warm" to "골드·웜톤",
        "purple" to "퍼플·바이올렛",
        "monochrome" to "무채색",
    )

    fun resolveEffectiveOverlayOpacity(cardOpacity: Float, globalOverride: Float?): Float {
        return (globalOverride ?: cardOpacity).coerceIn(0f, MAX_OVERLAY_OPACITY)
    }

    fun deviceColumnName(deviceName: String): String {
        val sb = StringBuilder()
        var lastUnderscore = false
        for (ch in deviceName.trim()) {
            if (ch.isLetterOrDigit()) {
                sb.append(ch)
                lastUnderscore = false
            } else if (!lastUnderscore && sb.isNotEmpty()) {
                sb.append('_')
                lastUnderscore = true
            }
        }
        val clean = sb.toString().trim('_')
        return if (clean.isEmpty()) "is_Device" else "is_$clean"
    }
}
