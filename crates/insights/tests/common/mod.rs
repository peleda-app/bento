//! The composition root of the tests: every extractor in the recommended order.

use std::sync::Arc;

use bento_insight::Extractor;
use bento_insights::Runner;

#[allow(dead_code)]
pub fn runner() -> Runner {
    let extractors: Vec<Arc<dyn Extractor>> = vec![
        Arc::new(bento_insight_unsubscribe::UnsubscribeExtractor::new()),
        Arc::new(bento_insight_structured::StructuredExtractor::new()),
        Arc::new(bento_insight_parcel::ParcelExtractor::new()),
        Arc::new(bento_insight_links::LinksExtractor::new()),
        Arc::new(bento_insight_code::CodeExtractor::new()),
    ];
    Runner::new(extractors)
}
