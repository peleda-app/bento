use rinse_doc_model::SafeUrl;
use rinse_mail::facts::{Price, When};

use crate::limits::{
    CODE_CHARS, MAX_DISPLAY_CHARS, MAX_ITEMS_BYTES, MAX_ITEMS_PER_MESSAGE, MAX_URL_BYTES,
};
use crate::{Confidence, Insight, InsightError, InsightKind, fits_identifier};

/// Checks one item against the contract. The runner runs it on every extractor's output and
/// every host runs it on items received from another node. Pure; never panics.
///
/// Rules: score at most 1000 and exactly 1000 for `Certain`; identifiers fit
/// [`fits_identifier`](crate::fits_identifier); codes are 4 to 12 ASCII letters, digits or `-`
/// with at least one digit; parcel numbers are uppercase ASCII letters and digits; display text
/// is one line of at most [`MAX_DISPLAY_CHARS`] characters without control, bidi or invisible
/// characters; action URLs are `https` or `http`, unsubscribe and every other URL `https` or
/// `http` within [`MAX_URL_BYTES`]; mailto addresses have one `@` and none of
/// `<>()[],;:"\?&=%#/` or white space; times and prices are in range.
pub fn validate_insight(item: &Insight) -> Result<(), InsightError> {
    if item.score > 1000 || (item.confidence == Confidence::Certain && item.score != 1000) {
        return Err(InsightError::Score);
    }
    match &item.kind {
        InsightKind::Code {
            value,
            origin_bound,
        } => {
            let n = value.chars().count();
            if !CODE_CHARS.contains(&n)
                || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                || !value.chars().any(|c| c.is_ascii_digit())
            {
                return Err(InsightError::Identifier);
            }
            opt_id(origin_bound.as_deref())?;
        }
        InsightKind::Action {
            url, host, label, ..
        } => {
            web_url(url)?;
            display(host.as_deref())?;
            display(label.as_deref())?;
        }
        InsightKind::Unsubscribe {
            https,
            mailto,
            one_click,
            one_click_signed,
            signed_by,
            list_id,
        } => {
            if *one_click_signed != signed_by.is_some() || (*one_click_signed && !*one_click) {
                return Err(InsightError::Structure);
            }
            opt_id(signed_by.as_deref())?;
            if let Some(url) = https
                && url.scheme() != "https"
            {
                return Err(InsightError::Url);
            }
            if let Some(url) = https {
                web_url(url)?;
            }
            if *one_click && https.is_none() {
                return Err(InsightError::Structure);
            }
            if https.is_none() && mailto.is_none() {
                return Err(InsightError::Structure);
            }
            if let Some(m) = mailto {
                mailto_address(&m.address)?;
                display(m.subject.as_deref())?;
                display(m.body.as_deref())?;
            }
            opt_id(list_id.as_deref())?;
        }
        InsightKind::Reservation(r) => {
            opt_id(r.number.as_deref())?;
            for text in [&r.name, &r.provider, &r.from, &r.to] {
                display(text.as_deref())?;
            }
            when(r.start)?;
            when(r.end)?;
            opt_url(r.url.as_ref())?;
        }
        InsightKind::Order {
            number,
            merchant,
            total,
            date,
            url,
            ..
        } => {
            opt_id(number.as_deref())?;
            display(merchant.as_deref())?;
            price(total.as_ref())?;
            when(*date)?;
            opt_url(url.as_ref())?;
        }
        InsightKind::Invoice {
            number,
            payee,
            total,
            due,
            url,
            ..
        } => {
            opt_id(number.as_deref())?;
            display(payee.as_deref())?;
            price(total.as_ref())?;
            when(*due)?;
            opt_url(url.as_ref())?;
        }
        InsightKind::Parcel {
            carrier_name,
            number,
            track_url,
            order_number,
            ..
        } => {
            if !fits_identifier(number)
                || !number
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            {
                return Err(InsightError::Identifier);
            }
            display(carrier_name.as_deref())?;
            opt_url(track_url.as_ref())?;
            opt_id(order_number.as_deref())?;
        }
        InsightKind::Pass {
            organization,
            description,
            relevant,
            ..
        } => {
            display(Some(organization))?;
            if organization.is_empty() {
                return Err(InsightError::Display);
            }
            display(description.as_deref())?;
            when(*relevant)?;
        }
    }
    Ok(())
}

/// Checks a message's items as a whole: each item valid, at most
/// [`MAX_ITEMS_PER_MESSAGE`], at most [`MAX_ITEMS_BYTES`] in postcard encoding.
pub fn validate_items(items: &[Insight]) -> Result<(), InsightError> {
    if items.len() > MAX_ITEMS_PER_MESSAGE {
        return Err(InsightError::TooMany);
    }
    items.iter().try_for_each(validate_insight)?;
    if encoded_len(items) > MAX_ITEMS_BYTES {
        return Err(InsightError::TooLarge);
    }
    Ok(())
}

/// The length of the postcard encoding of `items`; `usize::MAX` if it cannot be encoded.
pub fn encoded_len(items: &[Insight]) -> usize {
    postcard::to_allocvec(items).map_or(usize::MAX, |v| v.len())
}

fn opt_id(value: Option<&str>) -> Result<(), InsightError> {
    match value {
        Some(v) if !fits_identifier(v) => Err(InsightError::Identifier),
        _ => Ok(()),
    }
}

fn display(value: Option<&str>) -> Result<(), InsightError> {
    let Some(v) = value else { return Ok(()) };
    if v.chars().count() > MAX_DISPLAY_CHARS
        || v.chars().any(|c| {
            c.is_control() || rinse_text::is_bidi_control(c) || rinse_text::is_invisible(c)
        })
    {
        return Err(InsightError::Display);
    }
    Ok(())
}

fn web_url(url: &SafeUrl) -> Result<(), InsightError> {
    let scheme = url.scheme();
    if (scheme == "https" || scheme == "http") && url.as_str().len() <= MAX_URL_BYTES {
        Ok(())
    } else {
        Err(InsightError::Url)
    }
}

fn opt_url(url: Option<&SafeUrl>) -> Result<(), InsightError> {
    url.map_or(Ok(()), web_url)
}

fn mailto_address(address: &str) -> Result<(), InsightError> {
    let ok = fits_identifier(address)
        && address.matches('@').count() == 1
        && !address.starts_with('@')
        && !address.ends_with('@')
        && !address.chars().any(|c| "<>()[],;:\"\\?&=%#/".contains(c));
    if ok {
        Ok(())
    } else {
        Err(InsightError::Identifier)
    }
}

fn when(value: Option<When>) -> Result<(), InsightError> {
    match value {
        Some(w) if !w.is_valid() => Err(InsightError::Time),
        _ => Ok(()),
    }
}

fn price(value: Option<&Price>) -> Result<(), InsightError> {
    let Some(p) = value else { return Ok(()) };
    let (whole, frac) = match p.amount.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (p.amount.as_str(), None),
    };
    let digits = |s: &str, max: usize| {
        !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit())
    };
    let ok = digits(whole, 15)
        && frac.is_none_or(|f| digits(f, 4))
        && p.currency
            .as_deref()
            .is_none_or(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()));
    if ok { Ok(()) } else { Err(InsightError::Price) }
}
