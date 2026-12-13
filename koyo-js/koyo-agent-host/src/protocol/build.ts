import { z } from "zod";

/** A release of Koyo, as `0.2.0`. */
export const Release = z.string().min(1);

/**
 * The digest of the catalog of app control's tools a build serves, as lowercase hex
 * (`koyo_app_control::catalog_digest`): two builds of one digest serve the same tools.
 */
export const CatalogDigest = z.string().regex(/^[\da-f]{64}$/u);
