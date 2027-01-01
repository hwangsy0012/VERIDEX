package com.veridex.app

import com.veridex.app.bridge.BusinessCard
import com.veridex.app.bridge.ContactProfile
import com.veridex.app.bridge.DeviceLimitPayload
import com.veridex.app.bridge.ExtraField
import com.veridex.app.bridge.ForeignProfile
import com.veridex.app.bridge.SyncDeviceSlot
import com.veridex.app.bridge.VeridexHelpers
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ModelsAndOverlayTest {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    @Test
    fun cardSchemaV1RoundTripPreservesExpandedFieldsForeignProfileAndSyncFlags() {
        val original = BusinessCard(
            id = "card-s23-001",
            lastModifiedDevice = "S23Ultra",
            profile = ContactProfile(
                name = "홍길동",
                nameHanja = "洪吉童",
                credentials = listOf("변호사", "CPA"),
                company = "베리덱스 법무법인",
                department = "기업자문본부",
                title = "대표변호사",
                secondaryAffiliations = listOf("대한변협 이사"),
                mobiles = listOf("010-1234-5678"),
                directPhones = listOf("02-555-0100"),
                emails = listOf("hong@veridex.kr"),
                postalCode = "06236",
                addresses = listOf("서울 강남구 테헤란로 123"),
                snsLinks = listOf("https://linkedin.com/in/hong"),
                businessAreas = listOf("M&A", "지식재산"),
                careerHistory = listOf("서울중앙지방법원 판사"),
                certifications = listOf("ISO 27001 심사원"),
                slogan = "신뢰의 파트너",
                extraFields = listOf(ExtraField("내선", "704")),
                foreignProfile = ForeignProfile(
                    name = "Gildong Hong",
                    company = "VERIDEX Law LLP",
                    title = "Managing Partner",
                    mobiles = listOf("+82-10-1234-5678"),
                ),
            ),
            deviceSyncFlags = mapOf("is_PC" to true, "is_S23Ultra" to true),
        )

        val encoded = json.encodeToString(original)
        val decoded = json.decodeFromString<BusinessCard>(encoded)

        assertEquals(1, decoded.schemaVersion)
        assertEquals("홍길동", decoded.profile.name)
        assertEquals("洪吉童", decoded.profile.nameHanja)
        assertEquals(listOf("변호사", "CPA"), decoded.profile.credentials)
        assertEquals("06236", decoded.profile.postalCode)
        assertEquals("Gildong Hong", decoded.profile.foreignProfile?.name)
        assertTrue(decoded.profile.hasForeignProfile())
        assertEquals(true, decoded.deviceSyncFlags["is_PC"])
        assertEquals(true, decoded.deviceSyncFlags["is_S23Ultra"])
        assertEquals("010-1234-5678", decoded.profile.primaryPhone())
    }

    @Test
    fun legacyCardWithoutForeignProfileOrSyncFlagsDecodesCleanly() {
        val raw = """
            {
              "schema_version": 1,
              "id": "legacy-1",
              "profile": { "name": "김영희", "company": "한국테크" },
              "unknown_future_field": 42
            }
        """.trimIndent()
        val card = json.decodeFromString<BusinessCard>(raw)
        assertEquals("김영희", card.profile.displayName())
        assertFalse(card.profile.hasForeignProfile())
        assertTrue(card.deviceSyncFlags.isEmpty())
    }

    @Test
    fun overlayOpacityResolutionClampsToRange() {
        assertEquals(0.25f, VeridexHelpers.resolveEffectiveOverlayOpacity(0.25f, null), 0.0001f)
        assertEquals(0.60f, VeridexHelpers.resolveEffectiveOverlayOpacity(0.25f, 0.60f), 0.0001f)
        assertEquals(0.85f, VeridexHelpers.resolveEffectiveOverlayOpacity(0.25f, 1.40f), 0.0001f)
        assertEquals(0.0f, VeridexHelpers.resolveEffectiveOverlayOpacity(-0.3f, null), 0.0001f)
    }

    @Test
    fun deviceColumnNameMatchesRustRules() {
        assertEquals("is_PC", VeridexHelpers.deviceColumnName("PC"))
        assertEquals("is_S23Ultra", VeridexHelpers.deviceColumnName("S23Ultra"))
        assertEquals("is_Galaxy_S23_Ultra", VeridexHelpers.deviceColumnName("Galaxy S23 Ultra!"))
        assertEquals("is_Device", VeridexHelpers.deviceColumnName("   "))
    }

    @Test
    fun deviceLimitPayloadParsesFiveSlots() {
        val payload = DeviceLimitPayload(
            incomingDevice = "TabS9",
            existingDevices = (1..5).map { idx ->
                SyncDeviceSlot(
                    name = "Dev$idx",
                    columnName = "is_Dev$idx",
                    lastSyncedAt = "2027-01-01T00:00:00Z",
                )
            },
        )
        val encoded = json.encodeToString(payload)
        val decoded = json.decodeFromString<DeviceLimitPayload>(encoded)
        assertEquals("TabS9", decoded.incomingDevice)
        assertEquals(5, decoded.existingDevices.size)
        assertEquals("is_Dev5", decoded.existingDevices.last().columnName)
    }
}
